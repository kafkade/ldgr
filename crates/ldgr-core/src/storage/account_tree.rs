//! The account hierarchy with balances (release-alpha R-04, R-06).
//!
//! Account names are colon-separated paths (`Assets:Bank:Checking`). The tree
//! has one node per path prefix: real accounts, plus *implicit* parents that
//! exist only as a prefix of another account's name (`Assets:Bank`). A node's
//! subtree is every account named `<name>:…`, the same rule as the register.
//!
//! Balances are per commodity over all transactions that aren't deleted:
//! `own` is the node's own postings, `total` adds every descendant (archived
//! ones included, since their history still counts). Omitted amounts are
//! inferred as in the register. An amount that can't be resolved, or a total
//! that can't be represented exactly, never fails the read: the node and its
//! ancestors are marked `incomplete`, and an inexact commodity is left out.

use std::collections::{BTreeMap, HashMap};

use rusqlite::Connection;
use rust_decimal::Decimal;

use super::accounts::{self, AccountType, ListOptions};
use super::error::StorageError;
use super::register::{StoredPosting, Totals, resolve_postings, text};

/// One node of the account tree.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountNode {
    /// Full name, e.g. `Assets:Bank:Checking`.
    pub name: String,
    /// Last segment, e.g. `Checking`.
    pub segment: String,
    /// 0 for a root.
    pub depth: usize,
    /// `None` for an implicit parent.
    pub account_id: Option<String>,
    /// An implicit parent takes the type of its first real descendant.
    pub account_type: AccountType,
    pub archived: bool,
    pub own: Vec<(String, Decimal)>,
    pub total: Vec<(String, Decimal)>,
    /// Some amount of the account's own couldn't be resolved or totalled
    /// exactly, so `own` may miss part of it.
    pub own_incomplete: bool,
    /// The same for the whole subtree (`total`).
    pub incomplete: bool,
}

impl std::fmt::Debug for AccountNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountNode")
            .field("account_id", &self.account_id)
            .field("depth", &self.depth)
            .finish_non_exhaustive()
    }
}

#[derive(Default)]
struct Node {
    account: Option<(String, AccountType, bool)>,
    own: Totals,
    total: Totals,
    own_incomplete: bool,
    incomplete: bool,
    visible: bool,
}

/// Build the tree in depth-first order (siblings sorted by name, ignoring
/// case). With `include_archived` false, archived accounts are left out unless
/// they have a visible descendant (they stay as the path to it); their
/// balances still count in their ancestors. `cancelled` is polled during the
/// scan; when it returns `true` the read stops with [`StorageError::Conflict`].
///
/// # Errors
///
/// Only database errors and cancellation; ledger data never fails the read.
pub fn account_tree(
    conn: &Connection,
    include_archived: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<AccountNode>, StorageError> {
    let mut nodes: BTreeMap<Vec<String>, Node> = BTreeMap::new();
    let mut by_id: HashMap<String, Vec<String>> = HashMap::new();
    for a in accounts::list_accounts(conn, &ListOptions::default())? {
        let path: Vec<String> = a.name.split(':').map(str::to_string).collect();
        for i in 1..path.len() {
            nodes.entry(path[..i].to_vec()).or_default();
        }
        let node = nodes.entry(path.clone()).or_default();
        node.account = Some((a.id.clone(), a.account_type, a.archived));
        by_id.insert(a.id, path);
    }

    fold_postings(conn, &by_id, &mut nodes, cancelled)?;

    // Children before parents: merge each subtree into its parent.
    let keys: Vec<Vec<String>> = nodes.keys().cloned().collect();
    let mut by_depth = keys.clone();
    by_depth.sort_by_key(|k| std::cmp::Reverse(k.len()));
    for key in &by_depth {
        let node = nodes.get_mut(key).expect("key from map");
        node.own_incomplete |= node.own.has_unavailable();
        let mut total = node.own.clone();
        let children_total = std::mem::take(&mut node.total);
        let exact = total.merge(&children_total);
        node.incomplete |= node.own_incomplete || !exact || total.has_unavailable();
        node.visible |= node
            .account
            .as_ref()
            .is_some_and(|(_, _, archived)| include_archived || !archived);
        node.total = total;
        let (total, incomplete, visible) = (node.total.clone(), node.incomplete, node.visible);
        if key.len() > 1 {
            let parent = nodes
                .get_mut(&key[..key.len() - 1])
                .expect("prefixes exist");
            if !parent.total.merge(&total) {
                parent.incomplete = true;
            }
            parent.incomplete |= incomplete;
            parent.visible |= visible;
        }
    }

    let mut ordered = keys;
    // Segment by segment, ignoring case first, so each subtree stays together.
    ordered.sort_by_cached_key(|k| {
        k.iter()
            .map(|s| (s.to_lowercase(), s.clone()))
            .collect::<Vec<_>>()
    });
    let mut out = Vec::new();
    for (i, key) in ordered.iter().enumerate() {
        let node = &nodes[key];
        if !node.visible {
            continue;
        }
        let account_type = match &node.account {
            Some((_, t, _)) => *t,
            None => ordered[i + 1..]
                .iter()
                .take_while(|k| k.starts_with(key))
                .find_map(|k| nodes[k].account.as_ref().map(|(_, t, _)| *t))
                .unwrap_or(AccountType::Asset),
        };
        out.push(AccountNode {
            name: key.join(":"),
            segment: key.last().cloned().unwrap_or_default(),
            depth: key.len() - 1,
            account_id: node.account.as_ref().map(|(id, _, _)| id.clone()),
            account_type,
            archived: node.account.as_ref().is_some_and(|(_, _, a)| *a),
            own: node.own.nonzero(),
            total: node.total.nonzero(),
            own_incomplete: node.own_incomplete,
            incomplete: node.incomplete,
        });
    }
    Ok(out)
}

/// Add every resolved posting to its account's `own` totals, in register order
/// (date, then id), so an account's balance is exact here exactly when it is
/// in the register.
fn fold_postings(
    conn: &Connection,
    by_id: &HashMap<String, Vec<String>>,
    nodes: &mut BTreeMap<Vec<String>, Node>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), StorageError> {
    let mut stmt = conn.prepare(
        "SELECT t.id, NULL, NULL, NULL, NULL,
                p.id, p.account_id, p.amount_quantity, p.amount_commodity
         FROM transactions t JOIN postings p ON p.transaction_id = t.id
         WHERE t.deleted = 0
         ORDER BY t.date, t.id, p.posting_order",
    )?;
    let mut rows = stmt.query([])?;
    let mut current: Option<String> = None;
    let mut postings: Vec<StoredPosting> = Vec::new();
    let mut read = 0usize;
    loop {
        let row = rows.next()?;
        let same = match (row, &current) {
            (Some(r), Some(id)) => text(r, 0)? == Some(id.as_str()),
            _ => false,
        };
        if !same && current.take().is_some() {
            for (p, amount) in postings.iter().zip(resolve_postings(&postings)) {
                let Some(node) = by_id.get(&p.account_id).and_then(|k| nodes.get_mut(k)) else {
                    continue;
                };
                match amount {
                    Some(a) => node.own_incomplete |= !node.own.add(&a),
                    None => node.own_incomplete = true,
                }
            }
            postings.clear();
        }
        let Some(row) = row else { break };
        read += 1;
        if read.is_multiple_of(4096) && cancelled() {
            return Err(StorageError::Conflict(
                "cancelled because the vault was locked".into(),
            ));
        }
        if current.is_none() {
            current = Some(row.get(0)?);
        }
        postings.push(StoredPosting::from_row(row)?);
    }
    if cancelled() {
        return Err(StorageError::Conflict(
            "cancelled because the vault was locked".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::accounts::NewAccount;
    use crate::storage::schema::initialize;
    use crate::storage::sync::SyncContext;
    use crate::storage::transactions::{self, NewPosting, NewTransaction, TransactionStatus};

    fn setup() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        initialize(&mut conn).unwrap();
        conn
    }

    fn account(conn: &Connection, name: &str, account_type: AccountType) -> String {
        accounts::create_account(
            conn,
            &NewAccount {
                name: name.into(),
                account_type,
                commodity: None,
                parent_id: None,
                note: None,
            },
        )
        .unwrap()
        .id
    }

    fn txn(conn: &Connection, postings: &[(&str, Option<&str>, &str)]) -> String {
        transactions::create_transaction(
            conn,
            &NewTransaction {
                date: "2024-01-01".into(),
                status: TransactionStatus::Cleared,
                code: None,
                description: "x".into(),
                comment: None,
                postings: postings
                    .iter()
                    .map(|(a, q, c)| NewPosting {
                        account_id: (*a).into(),
                        amount_quantity: q.map(Into::into),
                        amount_commodity: (!c.is_empty()).then(|| (*c).into()),
                        balance_assertion_quantity: None,
                        balance_assertion_commodity: None,
                    })
                    .collect(),
                tags: Vec::new(),
            },
        )
        .unwrap()
        .id
    }

    fn tree(conn: &Connection, include_archived: bool) -> Vec<AccountNode> {
        account_tree(conn, include_archived, &|| false).unwrap()
    }

    fn bal(v: &[(String, Decimal)]) -> Vec<String> {
        v.iter().map(|(c, q)| format!("{q} {c}")).collect()
    }

    fn node<'a>(t: &'a [AccountNode], name: &str) -> &'a AccountNode {
        t.iter().find(|n| n.name == name).unwrap()
    }

    fn archive(conn: &Connection, id: &str, archived: bool) {
        let tx = conn.unchecked_transaction().unwrap();
        let ctx = SyncContext {
            device_id: "d".into(),
            lamport_clock: 1,
        };
        accounts::set_account_archived_with_sync_in(&tx, id, archived, &ctx).unwrap();
        tx.commit().unwrap();
    }

    #[test]
    fn hierarchy_with_implicit_parents_and_rollups() {
        let conn = setup();
        let checking = account(&conn, "Assets:Bank:Checking", AccountType::Asset);
        let savings = account(&conn, "Assets:Bank:Savings", AccountType::Asset);
        let cash = account(&conn, "assets:cash", AccountType::Asset);
        let eq = account(&conn, "Equity:Opening", AccountType::Equity);
        txn(&conn, &[(&checking, Some("10.50"), "USD"), (&eq, None, "")]);
        txn(
            &conn,
            &[
                (&savings, Some("2"), "USD"),
                (&savings, Some("3"), "EUR"),
                (&eq, Some("-2"), "USD"),
                (&eq, Some("-3"), "EUR"),
            ],
        );
        txn(&conn, &[(&cash, Some("1"), "USD"), (&eq, None, "")]);

        let t = tree(&conn, false);
        let names: Vec<_> = t.iter().map(|n| (n.depth, n.segment.as_str())).collect();
        assert_eq!(
            names,
            [
                (0, "Assets"),
                (1, "Bank"),
                (2, "Checking"),
                (2, "Savings"),
                (0, "assets"),
                (1, "cash"),
                (0, "Equity"),
                (1, "Opening"),
            ]
        );
        let bank = node(&t, "Assets:Bank");
        assert_eq!(bank.account_id, None);
        assert_eq!(bank.account_type, AccountType::Asset);
        assert_eq!(bank.own.len(), 0);
        assert_eq!(bal(&bank.total), ["3 EUR", "12.50 USD"]);
        assert_eq!(
            bal(&node(&t, "Equity:Opening").own),
            ["-3 EUR", "-13.50 USD"]
        );
        assert!(t.iter().all(|n| !n.incomplete));
    }

    #[test]
    fn implicit_parent_takes_a_descendant_type() {
        let conn = setup();
        account(&conn, "Weird:Root:X", AccountType::Liability);
        let t = tree(&conn, false);
        assert_eq!(node(&t, "Weird").account_type, AccountType::Liability);
    }

    #[test]
    fn archived_accounts_are_hidden_but_counted() {
        let conn = setup();
        let parent = account(&conn, "Assets:Old", AccountType::Asset);
        let child = account(&conn, "Assets:Old:Kept", AccountType::Asset);
        let gone = account(&conn, "Assets:Gone", AccountType::Asset);
        let eq = account(&conn, "Equity:E", AccountType::Equity);
        txn(
            &conn,
            &[
                (&gone, Some("4"), "USD"),
                (&parent, Some("1"), "USD"),
                (&child, Some("2"), "USD"),
                (&eq, None, ""),
            ],
        );
        archive(&conn, &parent, true);
        archive(&conn, &gone, true);

        let t = tree(&conn, false);
        assert!(t.iter().all(|n| n.name != "Assets:Gone"));
        // The archived parent stays as the path to its active child.
        assert!(node(&t, "Assets:Old").archived);
        assert_eq!(bal(&node(&t, "Assets").total), ["7 USD"]);
        assert_eq!(bal(&node(&t, "Assets:Old").total), ["3 USD"]);

        assert!(node(&tree(&conn, true), "Assets:Gone").archived);
        archive(&conn, &gone, false);
        assert!(!node(&tree(&conn, false), "Assets:Gone").archived);
        let _ = child;
    }

    #[test]
    fn renaming_a_parent_leaves_children_in_place() {
        let conn = setup();
        let parent = account(&conn, "Assets:Bank", AccountType::Asset);
        account(&conn, "Assets:Bank:Checking", AccountType::Asset);
        let tx = conn.unchecked_transaction().unwrap();
        let ctx = SyncContext {
            device_id: "d".into(),
            lamport_clock: 1,
        };
        accounts::rename_account_with_sync_in(&tx, &parent, "Assets:Main", &ctx).unwrap();
        tx.commit().unwrap();
        let t = tree(&conn, false);
        assert_eq!(node(&t, "Assets:Bank").account_id, None);
        assert_eq!(
            node(&t, "Assets:Main").account_id.as_deref(),
            Some(parent.as_str())
        );
        assert!(t.iter().any(|n| n.name == "Assets:Bank:Checking"));
    }

    #[test]
    fn bad_data_marks_nodes_incomplete_without_failing() {
        let conn = setup();
        let a = account(&conn, "Assets:A", AccountType::Asset);
        let b = account(&conn, "Assets:B", AccountType::Asset);
        let e = account(&conn, "Equity:E", AccountType::Equity);
        let max = "79228162514264337593543950335";
        txn(&conn, &[(&a, Some(max), "BIG"), (&e, None, "")]);
        txn(&conn, &[(&a, Some(max), "BIG"), (&e, None, "")]);
        txn(&conn, &[(&a, Some("5"), "USD"), (&e, None, "")]);
        // Two omitted amounts can't be inferred.
        txn(
            &conn,
            &[(&b, Some("1"), "USD"), (&e, None, ""), (&e, None, "")],
        );
        let deleted = txn(&conn, &[(&b, Some("100"), "USD"), (&e, None, "")]);
        transactions::soft_delete_transaction(&conn, &deleted).unwrap();

        let t = tree(&conn, false);
        let a_node = node(&t, "Assets:A");
        assert!(a_node.incomplete && a_node.own_incomplete);
        assert_eq!(bal(&a_node.total), ["5 USD"]);
        assert!(node(&t, "Assets").incomplete);
        assert_eq!(bal(&node(&t, "Assets").total), ["6 USD"]);
        let b_node = node(&t, "Assets:B");
        assert_eq!(bal(&b_node.total), ["1 USD"]);
        // A child's problem doesn't make the parent's own balance inexact.
        let assets = node(&t, "Assets");
        assert!(assets.incomplete && !assets.own_incomplete);
        assert!(node(&t, "Equity:E").incomplete);
        assert!(!format!("{t:?}").contains("USD"));

        assert!(matches!(
            account_tree(&conn, false, &|| true),
            Err(StorageError::Conflict(_))
        ));
    }

    #[test]
    fn exactness_matches_the_register_with_backdated_entries() {
        let conn = setup();
        let a = account(&conn, "Assets:A", AccountType::Asset);
        let e = account(&conn, "Equity:E", AccountType::Equity);
        let max = "79228162514264337593543950335";
        let at = |date: &str, amount: &str| {
            transactions::create_transaction(
                &conn,
                &NewTransaction {
                    date: date.into(),
                    status: TransactionStatus::Cleared,
                    code: None,
                    description: "x".into(),
                    comment: None,
                    postings: [(&a, amount), (&e, "")]
                        .iter()
                        .map(|(acct, q)| NewPosting {
                            account_id: (*acct).clone(),
                            amount_quantity: (!q.is_empty()).then(|| (*q).to_string()),
                            amount_commodity: (!q.is_empty()).then(|| "USD".to_string()),
                            balance_assertion_quantity: None,
                            balance_assertion_commodity: None,
                        })
                        .collect(),
                    tags: Vec::new(),
                },
            )
            .unwrap();
        };
        // Created in this order, so id order would overflow (1 + MAX) where
        // date order doesn't (MAX - MAX + 1).
        at("2024-03-01", "1");
        at("2024-01-01", max);
        at("2024-02-01", &format!("-{max}"));
        let t = tree(&conn, false);
        let a_node = node(&t, "Assets:A");
        assert!(!a_node.own_incomplete);
        assert_eq!(bal(&a_node.own), ["1 USD"]);
        let page = crate::storage::register::register(
            &conn,
            &crate::storage::register::RegisterQuery {
                account_ids: vec![a.clone()],
                limit: 10,
                ..Default::default()
            },
            &|| false,
        )
        .unwrap();
        assert_eq!(bal(&page.rows[0].account_balance), bal(&a_node.own));
        assert!(!page.rows[0].balance_incomplete);
    }
}

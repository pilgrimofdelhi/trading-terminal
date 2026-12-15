//! What the engine asks the server to do, and the bundle each step returns.
//!
//! The engine never places an order: it returns [`Action`]s, and the server
//! turns each into an order on the paper broker (all sells are of a long
//! position; every price is already on the instrument's tick). Each order the
//! server places carries the action's [`OrderRole`], and its fill comes back
//! through [`crate::Position::on_fill`] with that role.

use serde::{Deserialize, Serialize};

use crate::journal::JournalEvent;
use crate::position::{ExitReason, Product};

/// Which of a position's orders an order is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OrderRole {
    /// The buy that opens it.
    Entry,
    /// The broker-side SL-limit sell.
    Stop,
    /// A limit sell of part of it: the +partialAtPct% booking or a carry trim.
    Partial,
    /// A limit sell of all of it.
    Exit,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum Action {
    /// Buy `qty` with a limit at `limit` (role `Entry`).
    #[serde(rename_all = "camelCase")]
    PlaceEntry { market: String, qty: u32, limit: f64, product: Product },
    /// Place the SL-limit sell: triggers at `trigger`, then a limit at `limit`
    /// (role `Stop`). Also each morning for an MTF position: stops are day orders.
    #[serde(rename_all = "camelCase")]
    PlaceStop { position_id: String, market: String, qty: u32, trigger: f64, limit: f64 },
    /// Change the resting stop to this trigger, limit and quantity.
    #[serde(rename_all = "camelCase")]
    ModifyStop { position_id: String, market: String, qty: u32, trigger: f64, limit: f64 },
    /// Sell `qty` with a limit at `limit` (role `Partial`); the stop already
    /// covers only the rest.
    #[serde(rename_all = "camelCase")]
    PartialExit { position_id: String, market: String, qty: u32, limit: f64 },
    /// Cancel the position's other open orders (stop, partial), then sell all
    /// `qty` with a limit at `limit` (role `Exit`). Sent again for a position
    /// that already has an exit order, it means: re-price that order to `limit`.
    #[serde(rename_all = "camelCase")]
    Exit { position_id: String, market: String, qty: u32, limit: f64, reason: ExitReason, gap: bool },
    /// The carry: sell all `sell_qty` shares of the intraday position at
    /// market, then buy `keep_qty` of them back at market as MTF (role-less
    /// paper orders, each with the market-order slippage); `sell_qty −
    /// keep_qty` is the carry's trim. The server reports both fills to
    /// [`crate::Position::switched_to_mtf`], which sets the overnight stop at
    /// `stop`. A real broker cannot convert MIS to MTF (Dhan's Convert Position
    /// has no MTF), hence a sale and a new buy rather than a conversion.
    #[serde(rename_all = "camelCase")]
    SwitchToMtf { position_id: String, market: String, sell_qty: u32, keep_qty: u32, stop: f64 },
}

/// What one step decided: orders to place or change, journal lines to write,
/// and rupees realised by the fill it handled (for [`crate::RiskBook::add_realised`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub actions: Vec<Action>,
    pub events: Vec<JournalEvent>,
    pub realised: f64,
}

impl Outcome {
    pub fn is_empty(&self) -> bool {
        self.actions.is_empty() && self.events.is_empty() && self.realised == 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_serialize_with_the_action_tag() {
        let cases = [
            (Action::PlaceEntry { market: "index:A_NS".into(), qty: 10, limit: 100.1, product: Product::Mis }, r#"{"action":"placeEntry","market":"index:A_NS","qty":10,"limit":100.1,"product":"intraday"}"#),
            (
                Action::Exit { position_id: "p1".into(), market: "index:A_NS".into(), qty: 10, limit: 95.05, reason: ExitReason::StopGap, gap: true },
                r#"{"action":"exit","positionId":"p1","market":"index:A_NS","qty":10,"limit":95.05,"reason":"stopGap","gap":true}"#,
            ),
            (
                Action::SwitchToMtf { position_id: "p1".into(), market: "index:A_NS".into(), sell_qty: 5, keep_qty: 3, stop: 97.0 },
                r#"{"action":"switchToMtf","positionId":"p1","market":"index:A_NS","sellQty":5,"keepQty":3,"stop":97.0}"#,
            ),
        ];
        for (a, want) in cases {
            assert_eq!(serde_json::to_string(&a).unwrap(), want);
            assert_eq!(serde_json::from_str::<Action>(want).unwrap(), a);
        }
    }
}

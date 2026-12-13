//! The harness works from this crate: generated sessions go through `Fights` (spec/README.md). Not a module's tests; the
//! first use of the support every module's oracle tests build on.

use mmk_meter::Fights;
use mmk_proto::v1::event::Kind;
use mmk_testkit::sessions::session;
use proptest::prelude::*;

proptest! {
    #[test]
    fn a_generated_session_gives_ascending_fights_that_hold_no_more_than_was_hit(evs in session(80)) {
        let mut f = Fights::new(20.0);
        let mut hit_total = 0u64;
        for e in &evs {
            if let Some(Kind::Hit(h)) = &e.kind {
                hit_total += h.amount;
            }
            f.event(e);
        }
        let ids: Vec<u32> = f.all().map(|x| x.id).collect();
        prop_assert!(ids.windows(2).all(|w| w[0] < w[1]), "{ids:?}");
        let kept: u64 = f.all().map(|x| x.total()).sum();
        prop_assert!(kept <= hit_total);
    }
}

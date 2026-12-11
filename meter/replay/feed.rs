//! Packs meter views as one stream of updates (`feed::Feed`), for src/lib/__tests__/replay.test.ts:
//! a view (JSON) a line on standard input, the update made from it (JSON) a line on standard output.

use mmk_meter::feed::Feed;
use mmk_meter::view::MeterView;
use std::io::{BufRead, BufWriter, Write};

fn main() {
    let mut feed = Feed::default();
    let mut out = BufWriter::new(std::io::stdout().lock());
    for (n, line) in std::io::stdin().lock().lines().enumerate() {
        let line = line.expect("standard input");
        let view: MeterView = serde_json::from_str(&line)
            .unwrap_or_else(|e| panic!("view {}: not a meter view: {e}", n + 1));
        serde_json::to_writer(&mut out, &feed.pack(view)).expect("standard output");
        out.write_all(b"\n").expect("standard output");
    }
    out.flush().expect("standard output");
}

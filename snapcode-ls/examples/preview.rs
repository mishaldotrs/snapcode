//! Renders a sample snapshot so you can preview the look without Zed:
//!
//! ```sh
//! cargo run --example preview            # writes into target/preview/
//! cargo run --example preview -- out-dir # or a directory of your choice
//! ```

use std::path::PathBuf;

use snapcode_ls::config::Config;
use snapcode_ls::snap::{self, OutputFormat, SnapRequest};

const SAMPLE: &str = r#"use std::collections::HashMap;

/// Computes Fibonacci numbers with memoization.
fn fib(n: u64, memo: &mut HashMap<u64, u64>) -> u64 {
    if n < 2 {
        return n;
    }
    if let Some(&cached) = memo.get(&n) {
        return cached;
    }
    let result = fib(n - 1, memo) + fib(n - 2, memo);
    memo.insert(n, result);
    result
}

fn main() {
    let mut memo = HashMap::new();
    println!("fib(40) = {}", fib(40, &mut memo));
}
"#;

fn main() -> anyhow::Result<()> {
    let out_dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/preview".to_string()),
    );

    let config = Config {
        line_numbers: true,
        ..Config::default()
    };

    for format in [OutputFormat::Png, OutputFormat::Svg] {
        let request = SnapRequest {
            text: SAMPLE,
            file_name: Some("fib.rs".to_string()),
            extension: Some("rs".to_string()),
            language_id: Some("rust".to_string()),
            lines: None,
            format,
        };
        let path = snap::snap(&request, &config, Some(&out_dir))?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

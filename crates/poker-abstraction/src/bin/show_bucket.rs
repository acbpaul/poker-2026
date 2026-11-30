//! Shows how a hand is bucketed, to eyeball the abstraction.
//!
//! cargo run --release -p poker-abstraction --bin show_bucket -- "Qh Jh" "2h 9h 4c"

use poker_abstraction::buckets::{BoardStrengths, BucketScheme};
use poker_abstraction::draws::draws;
use poker_core::card::parse_cards;
use poker_core::fast::evaluate;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        eprintln!("usage: show_bucket \"<two hole cards>\" \"<3 to 5 board cards>\"");
        std::process::exit(2);
    }
    let hole = parse_cards(&args[0]).expect("bad hole cards");
    let board = parse_cards(&args[1]).expect("bad board");
    assert!(hole.len() == 2, "need exactly two hole cards");
    assert!((3..=5).contains(&board.len()), "board needs 3 to 5 cards");
    let hole = [hole[0], hole[1]];

    let strengths = BoardStrengths::new(&board);
    let mut cards = board.clone();
    cards.extend(hole);
    let rank = evaluate(&cards);
    let p = strengths.percentile(rank);
    let scheme = BucketScheme::default();
    let d = draws(hole, &board);
    println!("holdings possible on this board: {}", strengths.len());
    println!("made hand: {:?}", rank.category());
    println!("percentile: {p:.4}");
    println!("flush draw: {}, straight draw: {}", d.flush, d.straight);
    println!(
        "bucket: {} of {}",
        scheme.bucket(hole, &board, &strengths),
        scheme.bucket_count(board.len() as u8 - 2)
    );
}

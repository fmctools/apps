//! The chess engine: no heap, no floats, fixed arrays only.
//!
//! * `pos`    - 0x88 board, legal move generation, make/unmake, draw rules
//! * `eval`   - material and piece-square tables
//! * `search` - iterative deepening alpha-beta with a transposition table, null move, late move reductions and quiescence

pub mod eval;
pub mod pos;
pub mod search;

#[allow(unused_imports)]
pub use pos::{Move, Position, Status};
#[allow(unused_imports)]
pub use search::{Control, Engine, Level};

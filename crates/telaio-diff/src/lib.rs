//! A side by side comparer, in the style of IntelliJ's: [`CompareView`] shows a read only text on
//! the left and an editable one on the right, each in a telaio editor, and between them a strip
//! that joins each block of changed lines on one side to its lines on the other, with a `»`
//! button that puts the block of the right side back as it is on the left. The two sides scroll
//! together, the strip can be dragged to share the width differently, and a column of marks at
//! the right shows every block in the whole file.
//!
//! The blocks ([`state`]) are computed in memory with `similar` on the background executor after
//! every edit of the right side, so they follow every keystroke. The component reads no file and
//! runs no git: the app hands it both texts, its labels and how to build an editor, and saves the
//! right side itself (see [`CompareEvent::Reverted`]).
//!
//! Moved from ted's diff tab (ted #144), as the diff in one column ([`unified`], ted #167): the
//! lines of a git patch, with a check and a Revert per change block.

pub mod state;
pub mod unified;
mod view;

pub use state::{Block, BlockKind};
pub use unified::{UnifiedEvent, UnifiedLabels, UnifiedView};
pub use view::{CompareEvent, CompareLabels, CompareView, SideLabel, WorkSide};

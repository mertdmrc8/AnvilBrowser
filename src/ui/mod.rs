pub mod anim;
pub mod dialog;
pub mod icons;
pub mod layout;
pub mod popups;
pub mod renderer;

pub use anim::{
    ease_out_cubic, ChromeMotionSnapshot, ChromeMotionState, MotionStepResult, TweenFloat,
};
pub use dialog::{show_modal_dialog, DialogResult, DialogSpec, DialogTone};
pub use layout::{
    compute_layout, compute_layout_with_options, hit_test, scale_px, split_ratio_from_x,
    ChromeLayout, HitTarget, LayoutOptions, Rect,
};

use crate::storage::{Bookmark, DEFAULT_BOOKMARK_GROUP};

/// A single visible slot on the native Bookmarks Bar: either a top-level `"Genel"` bookmark
/// or a named bookmark folder grouping one or more bookmarks in deterministic order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookmarkBarSlot {
    Item(Bookmark),
    Folder {
        group_name: String,
        items: Vec<Bookmark>,
    },
}

/// Groups a flat list of bookmarks from `db.list_bookmarks()` into deterministic Bookmarks Bar
/// slots: top-level `"Genel"` (or empty-group) items first, followed by named folders in
/// first-seen order.
pub fn build_bookmark_bar_slots(bookmarks: &[Bookmark]) -> Vec<BookmarkBarSlot> {
    let mut top_items: Vec<BookmarkBarSlot> = Vec::new();
    let mut folders: Vec<(String, Vec<Bookmark>)> = Vec::new();
    for bm in bookmarks {
        let trimmed = bm.group_name.trim();
        if trimmed.is_empty() || trimmed == DEFAULT_BOOKMARK_GROUP {
            top_items.push(BookmarkBarSlot::Item(bm.clone()));
        } else if let Some((_, items)) = folders.iter_mut().find(|(name, _)| name == trimmed) {
            items.push(bm.clone());
        } else {
            folders.push((trimmed.to_string(), vec![bm.clone()]));
        }
    }
    for (group_name, items) in folders {
        top_items.push(BookmarkBarSlot::Folder { group_name, items });
    }
    top_items
}


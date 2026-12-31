//! Render the hook intro ("تشاهدون في هذا الفيديو") and prepend it to the main video.

mod badge;
mod probe;
mod render;
mod silence;
mod sounds;
#[cfg(test)]
mod tests;

pub use render::render_hook_intro_and_prepend_with_audio;
pub use render::render_hook_sections_with_audio;

//! The All-day control's three icons, as SVG both apps draw: a clock for
//! Intraday, a calendar page with a clock for All-day combined, and a dated
//! page for All-day only. The date is drawn as strokes rather than text, so
//! it looks the same without any font.

/// Intraday: a clock.
pub const INTRADAY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10" fill="#8B5CF6"/><circle cx="12" cy="12" r="8.5" fill="none" stroke="#FFFFFF" stroke-opacity="0.2" stroke-width="1"/><polyline points="12 7 12 12 16 14" stroke="#FFFFFF" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/></svg>"##;

/// All-day combined: a calendar page with a clock over its corner.
pub const COMBINED: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="2" y="3" width="14" height="15" rx="3" fill="#3B82F6"/><path d="M2 6a3 3 0 0 1 3-3h8a3 3 0 0 1 3 3v3H2V6z" fill="#2563EB"/><rect x="5" y="1" width="2" height="4" rx="1" fill="#F3F4F6"/><rect x="11" y="1" width="2" height="4" rx="1" fill="#F3F4F6"/><circle cx="16" cy="16" r="6" fill="#8B5CF6" stroke="#FFFFFF" stroke-width="1.5"/><path d="M16 13v3l2.5 2.5" stroke="#FFFFFF" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/></svg>"##;

/// All-day only: a calendar page showing a date.
pub const ONLY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="2" y="4" width="20" height="18" rx="3" fill="#3B82F6"/><path d="M2 7a3 3 0 0 1 3-3h14a3 3 0 0 1 3 3v4H2V7z" fill="#2563EB"/><rect x="6" y="2" width="2" height="4" rx="1" fill="#F3F4F6"/><rect x="16" y="2" width="2" height="4" rx="1" fill="#F3F4F6"/><path d="M7.5 14a1.9 1.9 0 0 1 3.8 0c0 1.4-1.5 2.3-3.8 4h3.9M12.8 12.3h3.7l-2.1 2.3c1.4-.1 2.4.7 2.4 1.8 0 1.1-.9 1.9-2.1 1.9-.9 0-1.5-.3-1.9-.9" stroke="#FFFFFF" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" fill="none"/></svg>"##;

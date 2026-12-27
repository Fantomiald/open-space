//! The icon of an app of the Mac, as the Finder draws it; its initial when macOS gives none. `src/command/AppIcon.tsx`.

use rune::{El, Image, ImageCache, SurfaceFit, TextStyle, Tx, el, row, text};
use snowkite_core::net::files::app_icon as address;
use snowkite_core::protocol::ComputerApp;

use crate::screens::shared::media::Fetch;
use crate::theme::sizes;
use crate::{Snowkite, icons};

pub(super) struct Icon {
    fetch: Fetch,
    image: Option<Image>,
    /// it can be shown, or never will
    settled: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum IconSize {
    Small,
    Medium,
    Large,
}

impl IconSize {
    fn points(self) -> f32 {
        match self {
            Self::Small => 20.0,
            Self::Medium => 36.0,
            Self::Large => 80.0,
        }
    }

    fn radius(self) -> f32 {
        match self {
            Self::Small => sizes::RADIUS_SM,
            Self::Medium => sizes::RADIUS_MD,
            Self::Large => sizes::RADIUS_LG,
        }
    }

    fn font(self) -> TextStyle {
        TextStyle::new(
            match self {
                Self::Small => sizes::TEXT_XS,
                Self::Medium => sizes::TEXT_MD,
                Self::Large => 20.0,
            },
            sizes::SEMIBOLD,
        )
    }
}

/// `session`: the one that uses the app, or `apps` for the ones agreed to for good.
pub fn app_icon(app: &Snowkite, session: &str, used: Option<&ComputerApp>, size: IconSize) -> El {
    let side = size.points();
    let c = &app.look.theme.colors;
    if let Some(used) = used.filter(|used| !used.bundle_id.is_empty()) {
        let path = address(session, &used.bundle_id);
        let mut all = app.computer.icons.borrow_mut();
        let icon = all.entry(path).or_insert_with_key(|path| Icon { fetch: Fetch::start(app, path), image: None, settled: false });
        let failed = icon.fetch.failed() || icon.image.as_ref().is_some_and(|image| image.error().is_some());
        if !failed {
            let shown = icon.image.as_ref().filter(|image| image.is_ready());
            let place = el().size(side, side).shrink_by(0.0).a11y_hidden();
            return match shown {
                Some(image) => place.key(format!("app-icon-{}", used.bundle_id)).pixels_fit(image.pixels(), SurfaceFit::Fit),
                None => place,
            };
        }
    }
    let letter = used.and_then(|used| used.name.chars().next()).map(|letter| letter.to_uppercase().to_string());
    let inside = match &letter {
        Some(letter) => text(letter.clone()).font(size.font()).color(c.text_secondary),
        None => icons::sized(icons::mac_apps(), sizes::ICON_SM).color(c.text_secondary),
    };
    tile(app, inside, size).key(format!("app-letter-{}", letter.unwrap_or_default()))
}

/// What stands where the icon of an app would.
pub(super) fn tile(app: &Snowkite, inside: El, size: IconSize) -> El {
    let c = &app.look.theme.colors;
    let side = size.points();
    row().size(side, side).shrink_by(0.0).items_center().justify_center().radius(size.radius()).fill(c.node).border(1.0, c.tint_2).a11y_hidden().child(inside)
}

pub(super) fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let waker = app.waker.clone();
    let computer = &mut app.computer;
    let mut changed = false;
    for icon in computer.icons.get_mut().values_mut().filter(|icon| !icon.settled) {
        icon.fetch.poll(tx);
        if let Fetch::Here(bytes) = &icon.fetch {
            let images = computer.images.get_or_insert_with(|| ImageCache::new(waker.clone().unwrap_or_else(|| std::sync::Arc::new(|| {}))));
            icon.image.get_or_insert_with(|| images.load(bytes.clone()));
        }
        icon.settled = icon.fetch.failed() || icon.image.as_ref().is_some_and(|image| image.is_ready() || image.error().is_some());
        if !icon.settled {
            tx.wake_after(super::LOOK);
        }
        changed |= icon.settled;
    }
    changed
}

/// The server is back: what could not come is asked for again.
pub(super) fn forget_failures(app: &mut Snowkite) {
    app.computer.icons.get_mut().retain(|_, icon| !icon.fetch.failed());
}

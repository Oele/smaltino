//! Places: a location message (`m.location`, MSC3488) read and written. A place is a point
//! on the earth in WGS 84 degrees, as a `geo:` URI carries it (RFC 5870), with how far off
//! it may be; the message says whether it is where the sender was or a pin they placed, and
//! may describe it in words. The map itself is the clients' (OpenStreetMap's tiles).

use matrix_sdk::ruma::{
    MilliSecondsSinceUnixEpoch,
    events::{
        location::AssetType,
        room::message::{LocationMessageEventContent, MessageType},
    },
};
use serde::Serialize;

use crate::{Error, Result, timeline::EventBody};

/// A point on the earth.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Place {
    /// Degrees north of the equator, -90 to 90 (south is below zero).
    pub latitude: f64,
    /// Degrees east of Greenwich, -180 to 180 (west is below zero).
    pub longitude: f64,
    /// How far from the point the place may be, in metres, where the sender said so.
    pub uncertainty: Option<f64>,
}

/// The most a place's uncertainty can mean, in metres: the earth's circumference. More is
/// what the sender made up, and an interface that counts it in whole metres may not cope.
const UNCERTAINTY_AT_MOST: f64 = 40_075_000.0;

// Only finite numbers make a place (`place`, `geo_uri`), so every one equals itself.
impl Eq for Place {}

impl Place {
    /// The place, if the numbers are a point on the earth.
    pub fn new(latitude: f64, longitude: f64, uncertainty: Option<f64>) -> Result<Self> {
        let on_earth = latitude.is_finite()
            && longitude.is_finite()
            && (-90.0..=90.0).contains(&latitude)
            && (-180.0..=180.0).contains(&longitude);
        let uncertainty = uncertainty.filter(|u| (0.0..=UNCERTAINTY_AT_MOST).contains(u));
        if on_earth {
            Ok(Self {
                latitude,
                longitude,
                uncertainty,
            })
        } else {
            Err(Error::NotAPlace)
        }
    }

    /// The place as a `geo:` URI: six decimals (a tenth of a metre) and the uncertainty
    /// in whole metres.
    pub fn geo_uri(&self) -> String {
        let uri = format!("geo:{:.6},{:.6}", self.latitude, self.longitude);
        match self.uncertainty {
            Some(u) => format!("{uri};u={}", u.round()),
            None => uri,
        }
    }
}

/// The place a `geo:` URI points at: latitude, longitude (an altitude after them is passed
/// over) and `u=`, in WGS 84, the only reference system there is to draw on these maps.
pub fn place(uri: &str) -> Option<Place> {
    let rest = uri.trim();
    let rest = rest
        .get(..4)
        .filter(|scheme| scheme.eq_ignore_ascii_case("geo:"))
        .map(|_| &rest[4..])?;
    let mut parts = rest.split(';');
    let mut numbers = parts.next()?.split(',');
    let latitude: f64 = numbers.next()?.trim().parse().ok()?;
    let longitude: f64 = numbers.next()?.trim().parse().ok()?;
    let mut uncertainty = None;
    for parameter in parts {
        let (name, value) = parameter.split_once('=').unwrap_or((parameter, ""));
        match name.trim().to_ascii_lowercase().as_str() {
            "u" => uncertainty = value.trim().parse().ok(),
            "crs" if !value.trim().eq_ignore_ascii_case("wgs84") => return None,
            _ => {}
        }
    }
    Place::new(latitude, longitude, uncertainty).ok()
}

/// What a location message says: its place, its words, and whose place it is.
pub(crate) fn body(content: &LocationMessageEventContent, text: String) -> EventBody {
    let description = content
        .location
        .as_ref()
        .and_then(|l| l.description.as_deref())
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(str::to_owned);
    EventBody::Location {
        text,
        place: place(content.geo_uri()),
        description,
        sender_was_there: content.asset_type() == AssetType::Self_,
    }
}

/// A location message: `place`, described in words or not, where the sender is
/// (`sender_was_there`) or a pin they placed. Its plain text, for clients that draw no
/// map, names the place by its `geo:` URI.
pub(crate) fn message(
    place: Place,
    description: Option<&str>,
    sender_was_there: bool,
) -> MessageType {
    let uri = place.geo_uri();
    let description = description.map(str::trim).filter(|d| !d.is_empty());
    let text = match description {
        Some(words) => format!("{words}: {uri}"),
        None if sender_was_there => format!("Location: {uri}"),
        None => format!("Place: {uri}"),
    };
    let mut content = LocationMessageEventContent::new(text, uri)
        .with_asset_type(if sender_was_there {
            AssetType::Self_
        } else {
            AssetType::Pin
        })
        .with_ts(MilliSecondsSinceUnixEpoch::now());
    if let Some(location) = content.location.as_mut() {
        location.description = description.map(str::to_owned);
    }
    MessageType::Location(content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_geo_uri_is_read() {
        assert_eq!(
            place("geo:52.370216,4.895168;u=12"),
            Some(Place {
                latitude: 52.370_216,
                longitude: 4.895_168,
                uncertainty: Some(12.0)
            })
        );
        // An altitude, another parameter, upper case, a reference system said outright.
        let p = place("GEO:-33.8568,151.2153,58;crs=WGS84;foo=bar").unwrap();
        assert!((p.latitude + 33.8568).abs() < 1e-9 && (p.longitude - 151.2153).abs() < 1e-9);
        assert_eq!(p.uncertainty, None);
    }

    #[test]
    fn what_is_no_place_on_earth_is_none() {
        for uri in [
            "",
            "geo:",
            "geo:52.37",
            "geo:91,4",
            "geo:52,181",
            "geo:NaN,4",
            "geo:inf,4",
            "geo:52,4;crs=moon",
            "https://www.openstreetmap.org/#map=16/52.37/4.89",
        ] {
            assert_eq!(place(uri), None, "{uri}");
        }
        assert!(Place::new(f64::NAN, 0.0, None).is_err());
        // A meaningless uncertainty is left out, not the place: one below nothing, or
        // more than the earth is round (`u=1e300` crashed the iOS app, whose whole metres
        // overflowed, wherever the place was shown).
        assert_eq!(place("geo:1,2;u=-5").unwrap().uncertainty, None);
        assert_eq!(place("geo:1,2;u=1e300").unwrap().uncertainty, None);
        assert_eq!(Place::new(1.0, 2.0, Some(1e300)).unwrap().uncertainty, None);
        assert_eq!(place("geo:1,2;u=40000000").unwrap().uncertainty, Some(4e7));
    }

    #[test]
    fn a_place_is_written_and_read_back() {
        let p = Place::new(52.370_216_4, 4.895_168_9, Some(11.6)).unwrap();
        assert_eq!(p.geo_uri(), "geo:52.370216,4.895169;u=12");
        let MessageType::Location(content) = message(p, Some("  The canal  "), false) else {
            panic!("not a location");
        };
        assert_eq!(content.body, "The canal: geo:52.370216,4.895169;u=12");
        assert_eq!(content.asset_type(), AssetType::Pin);
        let EventBody::Location {
            place: Some(back),
            description,
            sender_was_there,
            ..
        } = body(&content, content.body.clone())
        else {
            panic!("no place");
        };
        assert!((back.latitude - 52.370_216).abs() < 1e-9);
        assert_eq!(description.as_deref(), Some("The canal"));
        assert!(!sender_was_there);
        let MessageType::Location(own) = message(p, None, true) else {
            panic!("not a location");
        };
        assert_eq!(own.body, "Location: geo:52.370216,4.895169;u=12");
        assert_eq!(own.asset_type(), AssetType::Self_);
    }
}

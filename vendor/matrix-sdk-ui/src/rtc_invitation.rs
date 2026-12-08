// Copyright 2026 The Matrix.org Foundation C.I.C.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// Added for smaltino on 2026-12-08: MSC4075's call invitation of the newer shape under the
// older name, which ruma cannot read, is read as the `m.rtc.invite` it is. See vendor/README.md
// and vendor/matrix-sdk-ui.patch in the smaltino repository.

//! smaltino: MSC4075's invitation to a call in the shape it has now (`m.rtc.invite`: no
//! `notification_type`) can come under the older name, `org.matrix.msc4075.rtc.notification`,
//! which is its unstable name until the MSC is accepted. ruma requires `notification_type`
//! under that name, so it cannot read such an event, nor one that takes an invitation back
//! (nothing but its sticky key). Both are read here as the `m.rtc.invite` they are.

use ruma::{events::AnySyncTimelineEvent, serde::Raw};
use serde_json::Value;

/// The type of MSC4075's invitation to a call, which ruma does not know yet.
pub(crate) const RTC_INVITATION: &str = "m.rtc.invite";

/// Its unstable name, which ruma reads only in the first form, with `notification_type`.
const UNSTABLE_RTC_INVITATION: &str = "org.matrix.msc4075.rtc.notification";

/// Reads `raw` as ruma does; an invitation to a call of the newer shape under the older name,
/// or one that takes an invitation back there, which ruma cannot read, as an `m.rtc.invite`.
pub(crate) fn deserialize(
    raw: &Raw<AnySyncTimelineEvent>,
) -> Result<AnySyncTimelineEvent, serde_json::Error> {
    let error = match raw.deserialize() {
        Ok(event) => return Ok(event),
        Err(error) => error,
    };
    let Ok(mut event) = raw.deserialize_as_unchecked::<Value>() else {
        return Err(error);
    };
    if event["type"] != UNSTABLE_RTC_INVITATION || !newer_shape(&event["content"]) {
        return Err(error);
    }
    event["type"] = RTC_INVITATION.into();
    serde_json::from_value(event).map_err(|_| error)
}

/// Whether the content of a call invitation has the newer shape: one that names whom it is for
/// and says nothing of ringing, or one with nothing but its sticky key, in either spelling.
fn newer_shape(content: &Value) -> bool {
    let Some(fields) = content.as_object() else {
        return false;
    };
    let taken_back = !fields.is_empty()
        && fields.keys().all(|key| key == "sticky_key" || key == "msc4354_sticky_key");
    taken_back || (content["m.mentions"].is_object() && !fields.contains_key("notification_type"))
}


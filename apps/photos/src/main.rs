// SPDX-License-Identifier: MIT
use slint::ComponentHandle;

fn main() -> Result<(), slint::PlatformError> {
    azulejo::set_app_id("azulejo.photos");
    azulejo_photos::open(azulejo::asked())?.run()
}

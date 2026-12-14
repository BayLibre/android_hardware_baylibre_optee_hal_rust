//
// Copyright (C) 2026 BayLibre
// Copyright (C) 2023 The Android Open Source Project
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

//! KeyMint helper functions that are only suitable for non-secure environments
//!
//! Boot info from the Android properties, sent to the TA, which takes it only
//! if it has none from the bootloader.

use kmr_hal::env::get_property;
use kmr_hal::SerializedChannel;
use kmr_wire::keymint::ErrorCode;
use log::{debug, error, info};

/// Send the boot info from the properties to the TA.
pub fn send_boot_info<T: SerializedChannel>(channel: &mut T) {
    let boot_info = get_boot_info();
    debug!("Boot info: {boot_info:?}");
    let Err(e) = kmr_hal::send_boot_info(channel, boot_info) else {
        error!(
            "INSECURE: the TA took the Root of Trust from the Android properties, \
             not from the bootloader"
        );
        return;
    };
    // The KeyMint error code, 0 for a transport error.
    match e.service_specific_error() {
        c if c == ErrorCode::Unimplemented as i32 => {
            info!("The TA gets the boot info from the secure world")
        }
        c if c == ErrorCode::RootOfTrustAlreadySet as i32 => {
            info!("The TA already has other boot info")
        }
        c if c == ErrorCode::EarlyBootEnded as i32 => info!("Early boot ended, boot info not sent"),
        _ => error!("Failed to send the boot info: {e:?}"),
    }
}

/// Get boot information based on system properties.
///
/// This function is only suitable for use in a non-secure environment such as an emulator
/// (e.g. Cuttlefish).  On a real device, the boot information should be transferred from
/// the bootloader to the TA in a manner that cannot be affected by userspace/Android -- which
/// the system properties used here can be.
///
/// Copied from hardware/interfaces/security/keymint/aidl/default/hal/lib.rs.
pub fn get_boot_info() -> kmr_wire::SetBootInfoRequest {
    let vbmeta_digest = get_property("ro.boot.vbmeta.digest").unwrap_or_else(|_| "00".repeat(32));
    let verified_boot_hash = hex::decode(&vbmeta_digest).unwrap_or_else(|_e| {
        error!("failed to parse VBMeta digest hex data in '{vbmeta_digest}': {_e:?}");
        vec![0; 32]
    });
    let device_boot_locked = match get_property("ro.boot.vbmeta.device_state")
        .unwrap_or_else(|_| "no-prop".to_string())
        .as_str()
    {
        "locked" => true,
        "unlocked" => false,
        v => {
            error!("Unknown device_state '{}', treating as unlocked", v);
            false
        }
    };
    let verified_boot_key_digest =
        get_property("ro.boot.vbmeta.public_key_digest").unwrap_or_else(|_| "00".repeat(32));
    let verified_boot_key = match device_boot_locked {
        true => hex::decode(&verified_boot_key_digest).unwrap_or_else(|_e| {
            error!("Failed to parse Verified Boot key hex data in '{verified_boot_key_digest}': {_e:?}");
            vec![0; 32]
        }),
        // VTS-16+ requires the attested Verified Boot key to be 32 bytes of zeroes when the
        // bootloader is unlocked, so we ignore the property's value in that case. Behaviour
        // prior to VTS-16 is unspecified, so it's fine to return the same.
        false => vec![0; 32],
    };
    let verified_boot_state = match get_property("ro.boot.verifiedbootstate")
        .unwrap_or_else(|_| "no-prop".to_string())
        .as_str()
    {
        "green" => 0,  // Verified
        "yellow" => 1, // SelfSigned
        "orange" => 2, // Unverified,
        "red" => 3,    // Failed,
        v => {
            error!("Unknown boot state '{}', treating as Unverified", v);
            2
        }
    };

    // Attempt to get the boot patchlevel from a system property.  This requires an SELinux
    // permission, so fall back to re-using the OS patchlevel if this can't be done.
    let boot_patchlevel_prop = get_property("ro.vendor.boot_security_patch").unwrap_or_else(|e| {
        error!("Failed to retrieve boot patchlevel: {:?}", e);
        get_property(kmr_hal::env::OS_PATCHLEVEL_PROPERTY)
            .unwrap_or_else(|_| "1970-09-19".to_string())
    });
    let boot_patchlevel =
        kmr_hal::env::extract_patchlevel(&boot_patchlevel_prop).unwrap_or(19700919);

    kmr_wire::SetBootInfoRequest {
        verified_boot_key,
        device_boot_locked,
        verified_boot_state,
        verified_boot_hash,
        boot_patchlevel,
    }
}

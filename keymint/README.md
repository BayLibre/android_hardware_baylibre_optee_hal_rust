# KeyMint Rust HAL for OP-TEE

## Overview

This HAL implements the Android KeyMint v5 services with Google's Rust KeyMint
HAL library, `kmr-hal` (`system/keymint/hal`, `libkmr_hal`), for the KeyMint
Rust TA running in OP-TEE (`dba51a17-0563-11e7-93b1-6fa7b0071a51.ta`, sources
in `vendor/baylibre/optee_ta_rust/security_ta/keymint`).

The HAL talks to the TA through `libtee_optee_channel`
(`vendor/baylibre/optee_ta_rust/optee_channel`), over OP-TEE's GlobalPlatform TEE Client API
(`libteec`).

It is based on the AOSP Trusty KeyMint HAL service
(`system/core/trusty/keymint`). `Checklist.md` tracks the items of the "HAL
Service" checklist of `system/keymint/README.md`.

## Architecture

```
Android Framework (keystore2)
    ↓
IKeyMintDevice, IRemotelyProvisionedComponent,
ISecureClock, ISharedSecret (Binder AIDL)
    ↓
android.hardware.security.keymint-service.optee.rust (this HAL)
    - Uses libkmr_hal
    - Talks to the TA through libtee_optee_channel / libteec
    ↓
/dev/tee0 → SMC
    ↓
OP-TEE OS
    ↓
KeyMint Rust TA (dba51a17-0563-11e7-93b1-6fa7b0071a51.ta)
```

## Source Layout

| Path | Description |
|------|-------------|
| `keymint/src/keymint_hal_main.rs` | HAL service |
| `keymint/src/boot_info.rs` | Boot info from the properties, sent to the TA at startup |
| `keymint/Android.bp` | `android.hardware.security.keymint-service.optee.rust` |
| `keymint/provisioning/src/main.rs` | Tool that provisions the attestation IDs in the TA, once per device |
| `keymint/provisioning/Android.bp` | `keymint-optee-provision-ids` |
| `keymint/*.rc`, `keymint/*.xml` | init service and VINTF fragment |
| `keymint/Checklist.md` | "HAL Service" checklist of `system/keymint/README.md` |

## Services Provided

The HAL registers the four KeyMint services (`kmr_hal::ALL_HALS`), as
`default`:

1. **IKeyMintDevice** (v5): key generation, import, encryption, signing,
   attestation
2. **IRemotelyProvisionedComponent** (v3): remote key provisioning
3. **ISecureClock**: secure timestamps
4. **ISharedSecret**: shared secret negotiation

## Communication with the TA

The HAL opens one session to the TA at startup, shared by the four services.
Each `kmr-wire` (CBOR) request is sent with `WRITE` and the response is read
back in chunks with `READ` (`OpteeChannel::execute()`). The protocol is
described in `vendor/baylibre/optee_ta_rust/optee_channel/README.md`.

Requests are limited to 4000 bytes (`SerializedChannel::MAX_SIZE`, as in the
Trusty HAL), below the TA limit of 4096 bytes (`KEYMINT_MAX_BUFFER_LENGTH`).
The 4627-byte ML-DSA-87 signature is returned across multiple reads.

## Startup Sequence

Before registering the Binder services, the HAL:

1. On userdebug and eng builds, or on a user build of a device that sets
   `optee_keymint.boot_info_from_properties` to `true` (see below), sends
   `SetBootInfo`: the Root of Trust and the boot patch level, from the
   system properties (`ro.boot.vbmeta.*`, `ro.boot.verifiedbootstate`,
   `ro.vendor.boot_security_patch`). The TA decides whether to take it (see
   the TA `README.md`). A device sets the variable from its makefiles, as a
   string, since the TA `Android.mk` reads it too:
   - `$(call soong_config_set,optee_keymint,boot_info_from_properties,true)`:
     send it on user builds too, for a platform whose bootloader does not set
     the boot info PTA;
   - `$(call soong_config_set,optee_keymint,boot_info_from_properties,false)`:
     the HAL still sends it on userdebug and eng builds, and the TA rejects
     it, to test the boot info PTA.
   See Limitations.
2. Calls `kmr_hal::send_hal_info()`. It sends the OS version and the OS and
   vendor patch levels with `SetHalInfo`, then selects KeyMint v5 with
   `SetHalVersion(500)`.

The HAL does not send the attestation IDs: the TA reads them from its secure
storage.

## Attestation ID Provisioning

The attestation IDs are provisioned once per device with
`keymint-optee-provision-ids set-attestation-ids`, whose command line and
layout follow the Trusty provisioning tool
(`system/core/trusty/keymint/provisioning`). Each ID can be given as an option
(`--brand`, `--device`, `--product`, `--serial`, `--manufacturer`, `--model`,
`--imei`, `--imei2`, `--meid`). Otherwise, it is read from the same properties
as VTS (`ro.product.<name>_for_attestation`, then `ro.product.vendor.<name>`,
then `ro.product.<name>`, and `ro.serialno`), and a missing property is an
error. The IMEI and MEID are empty unless given (no cellular modem).

The TA stores the IDs and refuses any later provisioning. On a debuggable
build:

```bash
adb root
adb shell keymint-optee-provision-ids set-attestation-ids --dry-run   # print the IDs only
adb shell keymint-optee-provision-ids set-attestation-ids
```

Until then, ID attestation fails with `CANNOT_ATTEST_IDS`, and the RKP
`DeviceInfo` cannot be built.

## Device Integration

Adding the HAL to the product:

- Add `android.hardware.security.keymint-service.optee.rust` to `PRODUCT_PACKAGES`
- Add `keymint-optee-provision-ids` to `PRODUCT_PACKAGES`
- Add SELinux domain of the HAL, with access to `/dev/tee0`

## Compilation

The HAL is built by Soong as part of the product. To build it alone:

```bash
source build/envsetup.sh
lunch <target>
m android.hardware.security.keymint-service.optee.rust keymint-optee-provision-ids
```

Outputs:
- `/vendor/bin/hw/android.hardware.security.keymint-service.optee.rust`
- `vendor/bin/keymint-optee-provision-ids`

See the TA `README.md` for the TA build details.

## Configuration

The HAL uses:
- **TA UUID**: `dba51a17-0563-11e7-93b1-6fa7b0071a51`
- **KeyMint AIDL version 5** (`libkmr_hal`), with
  `android.hardware.hardware_keystore_V5.xml`
- **Init class**: `early_hal`, running as `system`. Like the Trusty service, it
  is `oneshot`: if it crashes, the device must be restarted.

## Debugging

HAL logs: `adb logcat -s keymint-hal-optee-rust`, at debug level on
debuggable builds (`ro.debuggable`), info level otherwise.

VTS: `VtsAidlKeyMintTargetTest`, `VtsAidlSecureClockTargetTest`,
`VtsAidlSharedSecretTargetTest`

## Dependencies

- `libkmr_hal`, `libkmr_wire`: Google KeyMint HAL library and wire format,
  with the KeyMint, RKP, SecureClock and SharedSecret AIDL interfaces
- `libtee_optee_channel` (`vendor/baylibre/optee_ta_rust/optee_channel`) / `libteec`
  (`vendor/optee/optee_client`): OP-TEE Client API
- `librustutils`: system properties
- `libhex`: vbmeta digests of the boot info (userdebug and eng builds, or
  opt-in)
- Android Binder libraries

## Limitations

1. **Boot info**: the KeyMint TA expects the bootloader to set the Root of
   Trust and the boot patch level, which Android cannot do. On a platform
   whose bootloader does not set it, the TA can take the boot info that the
   HAL sends from properties that Android can change. The HAL then logs
   `INSECURE: the TA took the Root of Trust from the Android properties`.
   On a user build, the HAL does not send it and the TA does not take it, so
   the TA has no Root of Trust unless the bootloader sets it, or the device
   sets `optee_keymint.boot_info_from_properties` to `true`.
2. **Attestation IDs**: provisioning is not restricted to the factory: any
   process with access to `/dev/tee0` can provision a device that has no IDs
   yet. See the TA `README.md` for the storage limitations.

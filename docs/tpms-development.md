# OBD-only TPMS service functions

## Phase 1: research and capability framework

Initial research target: 2014 Jeep Compass, Wireless Control Module (WCM).
The service information describes WCM data display and TPMS programming
functions, but does not establish the actual diagnostic request bytes,
response identifiers, or ELM327 accessibility for the target vehicle.
Candidate identification is not module detection. No transport operations
are implemented in this phase.

The framework consumes decoded make, model and year, without modifying the
VIN decoder. If the VIN decoder provides an incorrect make, eligibility
fails closed. No RF hardware, sensor activation, cloning or blank-sensor
programming is in scope.

## Transport work required before enabling any reads

- Establish the exact WCM network and diagnostic addressing from a verified
  vehicle-specific source or authorized diagnostic capture.
- Confirm adapter access to that network through the OBD connector.
- Use a documented read-only identification request and validate its
  responding ECU, service, payload and negative responses.
- Serialize adapter configuration and diagnostic transactions with ordinary
  PID polling, terminal commands and MCP requests. Do not hold the global
  connection registry lock during I/O.
- Restore original addressing, filtering, protocol and formatting before
  resuming ordinary polling. If restoration cannot be established,
  disconnect safely and report the failure.
- Keep replay/demo mode separate from live vehicle operations.
- Use bounded timeouts and test malformed, partial and unexpected replies.

## State-changing operations

Clear codes, sensor registration and relearn remain disabled. Future
implementation requires documented procedures, verified module identity,
known sensor IDs when required, explicit user confirmation and read-back
verification. A positive response alone is not proof of relearn completion.
Never disable TPMS or suppress genuine low-pressure warnings.

## Validation

Run from backend:

    cargo test --lib service::tpms

This phase adds four unit tests for candidate identification and capability
gating. It does not claim hardware compatibility or successful relearning.

## Phase 2: offline Toyota reference codec

Reference: [roosht3/tpms-relearn protocol notes](https://github.com/roosht3/tpms-relearn/blob/d8c9741e9319d03403c02e66b789f9a0814f54ad/docs/protocol.md) and [service implementation](https://github.com/roosht3/tpms-relearn/blob/d8c9741e9319d03403c02e66b789f9a0814f54ad/tpms_relearn/service.py), MIT licensed. Rust implementation is written from the documented wire layout, with the reference's attribution and license retained below.

The reference reports successful legacy CAN ID registration on a 2023 C-HR and a 2022 Corolla. The Toyota candidate profiles and offline single-frame decoder recognize the observed sensor-count and sensor-ID response formats. The decoder validates sender, extended address, length, response identifier, negative responses, sensor count, and unique nonempty IDs. It deliberately rejects segmented frames, pending replies and unrecognized layouts. Sensor slots are not wheel positions. The five-sensor count fixture is synthetic; it is not a separate live validation result.

No commands are dispatched, no live transport is connected, no frontend feature is enabled, and no write payloads are implemented. The untested Toyota UDS variant is out of scope for now. Jeep WCM addressing remains unverified; never use the Toyota profile on Jeep. Next: verified exclusive adapter transport, strict reply collection, restoration of settings, then read-only live validation.

Reference license: see [third-party notice](tpms-reference-license.txt).

## Phase 3a: exclusive adapter inspection

The new library API uses the existing OBD mutex and a scoped polling pause. It only accepts ATI and ATDPN, rejects replay/recording, checks for pending serial input, bounds read/write loops using the serial timeout and a deadline, validates a complete prompt-terminated response, restores the host serial timeout and disconnects on an uncertain exchange. It has no frontend/MCP handler. Busy access fails immediately rather than queuing. Five additional offline tests cover the pause guard, contention, demo/disconnected rejection, bounded response parsing, and adapter identification.

This is not live module detection. The ordinary terminal can change ELM configuration without tracking it; therefore CAN addressing changes and automatic restoration of the full adapter state are not yet implemented. No new ECU requests or write routines are enabled. Existing connection lifecycle and ordinary polling code remain unchanged. Timing and serial driver behavior still require live testing.

## Chrysler reference codec (offline, parallel to Phase 3 transport)

Reference: [latonita/jeep-canbus recorded probe log](https://github.com/latonita/jeep-canbus/blob/06e8f581e35774205c08b464210fc9fa5043d1e2/jeep-aux-and-can-gateway/docs/PROBE-LOG.md) and [TPMS signal definitions](https://github.com/latonita/jeep-canbus/blob/06e8f581e35774205c08b464210fc9fa5043d1e2/jeep-carputer/core/TpmsSignals.cpp), MIT licensed. See [reference license](tpms-chrysler-reference-license.txt). The Rust decoder is written from the documented wire layout and recorded responses. No vendor database or generated proprietary diagnostic tables are imported.

The reference vehicle is a 2005 Jeep Grand Cherokee WH 3.0 CRD, with WCM on CAN-B at 83.333 kbit/s, normal CAN identifiers 0x600/0x500 and KWP over CAN. Captured service 0x21 replies report four road-sensor pressure bytes in psi, and individual sensor replies include three unclassified bytes. Slot indices do not identify physical corners. Sensor IDs, temperature conversion, validity flags and pairing state are unverified. The reference log also provides service 0x18 DTC response fixtures. Decode only already reassembled PDUs, checking exact length, sender, expected service/identifier and count. Raw DTC status is retained; pending replies remain errors. No registration, clear, security access or transmit path is added.

Make/model/year identifies a research candidate, not an exact engine/platform match. The offline codec accepts the Grand Cherokee reference candidate and, with explicit experimental opt-in, the Compass candidate; Toyota remains excluded. No operations become live-enabled. Ordinary adapter access to the reference CAN-B network, and the 2014 Compass protocol, remain unverified. The source uses custom gateway hardware, not a demonstrated standard ELM327 connection. The separate carputer project has offline tests but reports no live hardware validation. Eight regression tests are added; compilation and execution still need validation.

## Experimental Compass compatibility

The 2014 Jeep Compass remains the primary live validation target. The Chrysler codec now requires an explicit read mode: ReferenceOnly for the Grand Cherokee candidate, or ExperimentalCompass for the Compass. Both use the recorded reference response layout, with identical sender, length, service, identifier and negative-response checks. Experimental decoding does not establish module identity, actual bus rate, addressing, pressure validity or sensor presence. Results from this mode must remain labeled experimental until verified with real Compass captures and independent pressure measurements. The two added tests use existing Grand Cherokee fixtures, not new Compass measurements.

This change does not enable live requests. Before a read-only compatibility probe can run, verify the actual network and adapter access, implement safe configuration restoration, confirm module identity, and require explicit experimental opt-in. Do not assume the Grand Cherokee's 83.333 kbit/s network is the Compass network. Unknown sensor IDs, temperature and pairing state remain unverified. No registration, relearn, clearing or security access is enabled.

## Expanded Chrysler read-only codec

Additional reference: [Hiworld TPMS poll specification](https://github.com/latonita/hiworld-custom-canbox/blob/b2f4f184bf0db21d009d8cf53e9e9b6f04de8000/docs/TPMS-POLL-SPEC.md) and [implementation](https://github.com/latonita/hiworld-custom-canbox/blob/b2f4f184bf0db21d009d8cf53e9e9b6f04de8000/app/logic/custom_decode.cpp). Independently written Rust from documented wire facts; no firmware code or vendor database imported. Accept exact six- or seven-byte sensor PDUs, retain the optional last byte, and validate normal-address single frames using declared PCI length. Toyota extended addressing is unchanged. Candidate temperature (raw minus 50, FF unknown), battery/trigger/state bits and diagnostic warning bits are unverified. The reference contradicts itself about temperature validation and individual pressure offset differs from earlier evidence. Prefer 21 3B and preserve raw individual pressure. Never automatically classify very low pressure as an absent sensor. Slot positions remain unmapped. New tests use synthetic/reference data, not Compass captures.

The [JL PowerNet scripts](https://github.com/rstellhorn/jeep-jl-powernet-scripts/blob/main/tkcan.py) describe passive 0x296 CAN-C tire data for 2018+ JL with a different scale (7 kPa/count). This is not imported into the older WCM profile. No live requests, configuration changes, registration, DTC clearing or dependencies are added. Five additional offline tests; staleness tracking and multi-frame transport remain future work.

## Phase 3b.1: known-baseline configuration transaction foundation

ELM command semantics reference: [ELM327L datasheet](https://www.elmelectronics.com/wp-content/uploads/2017/04/ELM327L_DSB.pdf). The offline configuration planner handles a deliberately limited subset of standard 11-bit CAN adapter settings: transmit header, default or exact receive filter, echo, linefeeds, headers, spaces, DLC display, automatic formatting and automatic flow control. It refuses an unknown baseline and invalid identifiers, generates only typed AT setting commands, reapplies the receive filter after a changed header, and constructs an explicit restoration plan. An exact single OK acknowledgement (optional matching echo) is required. Any failed or ambiguous acknowledgement invalidates the mock channel and stops further I/O; restoration failure is distinct from setup failure. Six new tests cover the plan, no-op, header/filter ordering and failure at every setup and restoration step.

There is intentionally no production implementation of the configuration channel or ECU transaction callback. A caller-supplied baseline is not a hardware snapshot. ATDPN does not prove address/filter/formatting state, and ordinary terminal commands can change untracked state. Before wiring this to a real serial adapter, establish exclusive ownership, prove a known baseline including addressing mode, flow-control mode, response enablement and timing, and enforce prompt synchronization and disconnect on failure. No persistent protocol setting or bitrate is changed. Do not infer a Compass bitrate from the WH reference. Nonstandard user CAN protocols and adapter capability checks are deferred. No TPMS requests, security access, clearing or registration are enabled. Compilation and hardware tests remain pending.

## Shared enhanced diagnostics foundation (before Phase 3b.2)

The existing adapter inspection, configuration planner and ISO-TP single-frame decoder now live under `backend/src/diagnostics/`. Shared protocol errors contain only communication/response failures, while TPMS retains its existing domain error API and compatibility wrappers. The old `service::tpms::transport` import is a re-export, not a second implementation. New KWP local-identifier and UDS two-byte DID reply helpers share envelope validation, including exact negative responses. All original test bodies are retained; generic tests moved with their implementations. Three additional tests cover KWP, UDS and TPMS error compatibility. Existing PID polling, VIN, TPMS profile selection and live-operation gating are unchanged. This is not an implementation of complete KWP/UDS session handling or multi-frame transport. No vendor database imported; no new dependency or ECU request added. Run `cargo test --lib diagnostics::` and `cargo test --lib service::tpms` to cover both test namespaces. The generic signal model, TPMS sensor model and production adapter state tracking remain next steps. Compilation remains pending.

## Early TPMS frontend development preview

The TPMS Service sidebar screen exposes only two new Tauri commands: offline preview and read-only adapter inspection. Profiles are an explicit offline selection, never authorization to access an ECU. Chrysler previews decode the recorded WH pressure, individual sensor and fault fixtures via the existing Rust codecs, including experimental Compass mode, and label their origin. Toyota previews use synthetic sensor IDs and verify a complete snapshot. Neither preview claims connected-vehicle readings. The adapter inspection command runs the existing bounded ATI/ATDPN inspection on a blocking worker, with the OBD mutex and no connection registry lock held during I/O; an uncertain exchange may disconnect as before. Demo/replay/recording restrictions remain enforced by the backend. No WCM/TPMS requests, registration, clearing or relearn handler is enabled. Live buttons are disabled. Two binary unit tests exercise preview capability gating and source labeling; run cargo test --bin obdium bridge::tpms in addition to library tests. Frontend integration and live adapter inspection still require build and runtime validation.

## Experimental live Compass pressure trace (early testing)

A deliberately limited one-shot probe is available before full Phase 3b.2 restoration. Explicitly confirm a parked 2014 Compass with ignition on and engine off. Requires a fixed standard 11-bit CAN protocol (6 or 8) chosen by the user; no automatic search or bitrate change. Inspect ATI and ATDPN, reset the adapter (not the ECU) using ATZ, require the same fixed protocol afterwards, configure the reference normal-address CAN header/filter and raw formatting with exact acknowledgements, recheck protocol and send only a single reference pressure read (02 21 3B with padding). No auto flow control or multi-frame continuation; no retry. The reference IDs 0x600/0x500 are from the Grand Cherokee WH, not verified on Compass or on the selected bus. Capture complete or partial accepted ASCII bytes and error for each exchange. Candidate decoding requires exactly one matching normal-address frame and strict pressure layout; identity, pressure, slot assignment and sensor health are unverified. NO DATA is not proof of absence. The OBD mutex and poll pause protect the exchange, and the connection is discarded after any attempt, including setup failure; ordinary reconnect is required because complete prior adapter configuration restoration has not been implemented. Adapter reset may be unsupported; if any setup step fails, no pressure request is issued. No ECU writes or session changes are enabled. This is not a full passive bus capture. Five additional mock tests; compilation and hardware validation pending. The guided automatic relearn proposal is deferred in favor of actual adapter observation.

## Compass diagnostic gateway investigation: identification and pressure capture

The parked 2014 Compass experimental probe now accepts only fixed ELM protocol 6 (11-bit, 500 kbps). This is a diagnostic-network choice, not proof of the internal WCM bus or gateway routing. The reference [WH module identification capture](https://github.com/latonita/jeep-canbus/blob/06e8f581e35774205c08b464210fc9fa5043d1e2/jeep-aux-and-can-gateway/docs/PROBE-LOG.md) documents 1A 87 at 0x600/0x500. The UI defaults to that identification request, with a separate 21 3B pressure choice. One ECU request per connection, no automatic fallback, no flow control, no session changes, no writes. Matching 5A 87 single frames retain the exact declared PDU; matching first frames retain only the captured bytes and declared length. Neither proves module identity or extracts a part number. Incomplete frames are explicitly labeled, malformed/negative/unexpected replies remain raw, and the connection is closed as before. The user must reconnect normally between captures. The pressure probe remains available separately. Four new mock tests cover protocol gating, complete and partial identification and malformed replies. Actual Compass address, routing and response layout remain unverified. Compilation/runtime testing pending.

## Phase 3d.1: bounded multi-frame identification capture

The shared diagnostics ISO-TP reassembly module now accepts ordered standard-ID classic CAN normal- or extended-address responses. It validates the sender, address, frame type, declared 12-bit length, sequence (including rollover), required data bytes and absence of trailing frames. Only padding in the final frame is discarded. Valid incomplete captures are explicitly incomplete. A separate strict ELM text parser accepts header-bearing spaced raw frames and rejects mixed status lines or malformed tokens. The experimental Compass identification probe now requires exact acknowledgements for AL, FCSH600, FCSD300005, FCSM1 and CFC1 after the existing fixed protocol 6 and receive-filter setup. These use ELM327 adapter-managed flow control with a 5 ms requested separation time; see [ELM327 datasheet](https://www.elmelectronics.com/wp-content/uploads/2017/01/ELM327DS.pdf), CAN flow control section. Acknowledgements do not prove clone capability. Only one allowlisted identification read is sent, with the adapter handling transport flow-control frames; no manual continuation, retry or additional diagnostic request. Identification decoding is limited to 512 PDU bytes, 80 formatted frames and existing 4096-byte response/deadline bounds. It displays complete or partial matching 5A 87 bytes and frame count, not a verified part number or module identity. Pressure remains single-frame with CFC0. The connection is discarded as before; no ECU writes or new dependencies. Twelve new tests cover shared reassembly, ELM parsing and probe integration. Actual adapter compatibility, module addresses and vehicle validation remain pending. The host parser is not a substitute for adapter-side timeout/flow-control enforcement.

## ATI responsiveness fix

Integrate disconnect lifecycle changes from c0b9291 without replacing TPMS invokes. The terminal decodes the JSON string, allows one worker transaction, pauses polling with RAII, bounds mutex acquisition to approximately two seconds and executes I/O off the event thread. ATI uses bounded raw prompt transport rather than PID parsing; an uncertain exchange disconnects. Periodic polling and connection monitoring skip contended locks. Once-only requests run on a dedicated thread. Connection status requests no longer wait in the event callback. The startup ATI port scanner is unchanged; remaining synchronous callbacks and OS driver behavior are not proven responsive. Hardware confirmation pending; no new TPMS operations enabled.

## Generic read access foundation

`service/tpms/access.rs` provides typed read plans, profile-owned routes, single-frame request encoding and a common observation dispatcher using strict shared ISO-TP reassembly. The Chrysler and Toyota codecs are reused. The HMC/KMC reference is based on [DohyunKang/TPMS_DTC](https://github.com/DohyunKang/TPMS_DTC/blob/80308862d6e4c5444c008cb46bab0c0786fc4133/TPMS_DTC/Main.cs), with independently written decoding and no assumed vehicle fitment. It retains all 32 sensor ID bits without inventing sentinel semantics, and keeps unknown status/DTC layouts raw. The Toyota legacy read plans use extended addressing, not the normal-address Compass setup. All observations explicitly remain unverified. Only the existing confirmed Compass one-shot worker is wired to live access, now using the shared catalog and decoder for identification, aggregate pressures, numbered sensor readings, slot diagnostics and read-only faults. Other profiles remain offline. The worker still requires fixed protocol 6, verified setup acknowledgements, and closes the connection; the Compass internal bitrate and gateway route remain unknown. No new session, security, clear, relearn or registration command. No wireless dependencies. Six new tests cover plans, response validation, unknown fields, Toyota and HMC/KMC fixtures and the live worker mock. Hardware and full Rust build pending.

## Simplified live TPMS scan

The frontend now has a single Scan TPMS action, using the VIN-derived identity cached on the active OBD connection. Only the existing 2014 Compass candidate route is enabled. No sample data or manual profile selector. The scan uses negotiated protocol 6 (including automatic A6), reads pressure first and optionally captures module identification, and retains all replies in a copyable transcript. No ATI, ATZ, security access, write, registration, or relearn request. After a complete prompt, restore the normal dashboard configuration and require a matching 0100 reply and protocol check; close the connection on uncertain transport or failed recovery. Restoration returns to standard dashboard settings, not arbitrary terminal customizations. No route or pressure layout is verified for Compass. Other manufacturers remain offline. Five new mock regression tests; Rust build and vehicle validation pending.

## First live Compass capture and guarded additional reads

The supplied 2014 Compass trace establishes diagnostic CAN protocol 6, request 600 / response 500, 21 3B -> 61 3B 21 22 22 21, and a complete 22-byte 1A 87 response ending in ASCII 05026218AQ. Ordinary ECU 0100 responses confirm recovery of dashboard communication. Use this observed part-number field, length, and matching response envelope to recognize the captured variant; other metadata bytes are not assumed stable. On that variant only, the existing scan attempts four sensor records, four slot diagnostics and one read-only fault record using existing Chrysler reference plans. The trace records failures independently; unknown fields stay unknown. Malformed, pending or transport failures stop the additional sequence; existing restoration/disconnect rules apply. Pressure scale, wheel mapping, sensor status layouts and fault layout are not yet verified for Compass. No writes or sensor ID guesses. Three mock tests added using the supplied capture and synthetic additional replies. Full build and added vehicle reads require validation.

## Vehicle capture: 2014 Jeep Compass, WCM 05026218AQ

The supplied live scan returned positive, decodable responses for all nine guarded reads and restored protocol 6 with both 7E8 and 7E9 answering 0100. This is evidence for this vehicle/module's read route and response shapes, not universal fitment or verification of physical measurements. The regression fixture in probe.rs replays the complete command sequence including padding, both ECU replies and restoration.

| Slot | Individual PDU | Diagnostic PDU | Candidate PSI | Candidate °C |
| --- | --- | --- | ---: | ---: |
| 1 | 61 20 22 4B FF 81 C2 | 61 25 00 00 | 34 | 25 |
| 2 | 61 21 22 48 FF 81 C2 | 61 26 00 00 | 34 | 22 |
| 3 | 61 22 23 4C 7F C3 C3 | 61 27 00 00 | 35 | 26 |
| 4 | 61 23 21 59 05 03 C0 | 61 28 40 00 | 33 | 39 |

Aggregate PDU 61 3B 22 22 23 21 agrees byte-for-byte with the individual pressure bytes. Expose per-slot agreement as true, false or unavailable. Only matching individual samples receive the same candidate kPa conversion in this live profile; the aggregate is not overwritten. A difference may reflect measurement updates between requests. All observations retain verified=false and complete raw PDUs; unknown bytes, status semantics, sensor IDs, physical wheel positions, pressure units and temperature conversion remain unverified.

Fault PDU 58 01 55 04 E0 decodes to C1504, raw status E0. The [2014 Compass 2.4L WCM diagnostic index](https://lemon-manuals.la/Jeep/2014/Compass%20Latitude%2C%202.4L%20Eng%20VIN%20B%2C%20AWD%2C%20Automatic%20CVT%20Trans/Repair%20and%20Diagnosis%20%28Single%20Page%29/Body%20%26%20Frame/Door%20Locks/%28Wireless%20Control%20Module%20%28WCM%29%20-%20Electrical%20Diagnostics%29/Diagnostic%20Code%20Index/) lists sensor 4 internal fault. Display that description only on the captured module variant. Slot 4 also returned raw fault byte 40; do not generalize that correlation to a defined bit or infer active/stored state. Bytes beyond the declared diagnostic PDU are padding, not additional sensor fields. No new diagnostic requests, writes, sensor ID guesses or relearn access. Two replay regression tests added; new build and tests pending.

## Phase 5: optional unclassified WCM identifier research

The second successful Compass scan repeated all nine reads, all four pressure comparisons and normal OBD-II restoration. Its pressure frame ended in C0 rather than 00, outside the declared six-byte PDU. The payload was unchanged.

The [related Grand Cherokee WCM probe log](https://github.com/latonita/jeep-canbus/blob/master/jeep-aux-and-can-gateway/docs/PROBE-LOG.md) records four-byte values for 21 30 through 21 34, but explicitly leaves their meaning unresolved (TPMS IDs or possibly RKE identifiers). These are not established sensor-ID reads. The normal Compass scan remains unchanged. A separate unchecked, one-scan opt-in allows exactly 21 30 through 21 33 only after matching the captured 05026218AQ module and completing the existing guarded sequence. The catalog accepts only the exact four-byte response data, preserving it as an unclassified Raw observation; sensorId stays null. Unsupported replies are recorded, uncertain or security-denied replies stop the sequence, no unlocking or retry. No new write, session, registration or relearn operation. No fifth record requested. Values are only in the local copyable trace, not assigned to tires. Confirm meaning and byte order with an independent TPMS RF tool or WCM Data Display before exposing them as sensor IDs. Research tests use synthetic/related-vehicle identifier responses, not a Compass capture. Rust compilation and new live research are pending.

## Phase 5: successful Compass identifier capture

The next vehicle scan with optional research enabled completed 13/13 additional reads, including four positive 61 30 through 61 33 replies with exactly four data bytes each. All four pressure comparisons matched and ordinary OBD-II communication was restored. This verifies response availability and shape on the tested 05026218AQ module, not the meaning, byte order as an integer, or slot mapping of the identifier records. The new full sequence replay regression uses synthetic replacement identifier bytes (including high-bit and leading-zero cases); no owner-specific identifier values are stored in the repository. Sensor observations must still have sensorId=null and verified=false.

The TPMS panel reports decoded normal and research records separately, with a collapsed optional identifier results section showing eight hexadecimal digits in received byte order. The section is cleared on rescan or connection changes, shown only for opted-in scans on the recognized module, and does not assign IDs to sensor tiles. The complete local trace may include private identifiers; keep it private. No additional requests, writes, registration, relearn or wheel mapping are introduced. Independent RF/scan-tool comparison remains required before claiming sensor identity. New replay test and frontend changes require build and runtime validation.

## Identifier research checkbox lifecycle

Keep the optional research selection checked while scanning and between manually initiated scans on the same connection. Disable it during the scan and reset it on connection changes. Each scan snapshots the checkbox value before starting I/O. No changes to diagnostic requests or backend guards.

## Phase 5: changing sensor measurements and consecutive scan comparison

The latest 13-read Compass capture confirmed the checkbox lifecycle and successful recovery. Aggregate pressure bytes changed from 22 22 23 21 to 22 21 22 21; slots 2 and 3 also changed their individual temperature and status bytes (42/A1 and 43/A1 respectively). Slots 1 and 4 individual PDUs were unchanged. Slot 4 still reported 40 00 diagnostics and the module still returned C1504/E0. All four unclassified identifier records were unchanged. This supports the ability to observe record changes, but does not prove any sensor's RF measurement age, fault activity, ID type or wheel location. The new replay test uses the actual changing diagnostic payloads and synthetic replacement identifiers.

The frontend retains only the prior complete, corroborated normal sensor scan in memory, for the recognized 05026218AQ module on the same connection. It compares complete individual PDUs (excluding CAN padding) and labels them changed or unchanged; no claim of freshness, age or fault is made. The baseline is cleared when a scan fails, becomes incomplete or loses pressure agreement, or the connection changes. A fresh connection or first scan shows no comparison. No persistent tracking, new requests, writes, sensor ID interpretation, pressure unit or checkbox changes. Rust replay and frontend runtime validation remain pending.

## Phase 5: corrected sensor hardware and independent ID validation

The owner identifies the installed sensors as four Schrader Solutions 33500 EZ-sensors (33500-4 package), superseding the earlier SB-33610 identification. This is owner-reported hardware, not something identified through the WCM. The sensors are programmable for 314.9, 315 and 433 MHz applications; the actual programmed RF profile has not been independently measured. The owner initially reported new IDs and subsequently indicated that three sensors may have been cloned. The actual programmed IDs and cloning history remain unconfirmed.

Schrader documents vehicle-specific programming, creation of new IDs, and copying an existing sensor ID as separate from learning the installed IDs into the vehicle. This does not document Chrysler WCM local identifier numbers, byte order, sensor status bits or diagnostic scaling. Do not use the sensor brand or the common prefix of three captured records to infer any of those fields. The four returned candidate records are distinct, but cannot rule out duplicates among the IDs actually transmitted by the installed sensors.

The 2014 Compass 2.4L service diagnostic listing for C1504 includes an ID mismatch check comparing sensor IDs read with the TPM-RKE analyzer against the WCM configuration. The captured slot-4 diagnostic bytes and DTC are evidence of a reported fault, not confirmation of an active hardware failure or a physical wheel position. The full service page was not accessible during this research; the indexed diagnostic excerpt supports the ID comparison only.

### Read-only verification checklist

1. Record the vehicle configuration and tool make/model. Use a compatible TPMS RF activation/diagnostic tool in read mode on each installed wheel, selecting the correct vehicle application.
2. Privately record wheel position, transmitted ID, the tool's displayed ID radix/format, pressure, temperature and any available sensor status. If a sensor does not reply, record that rather than substituting a value. Compare pressure against a reliable tire gauge with the tires set to the vehicle placard recommendation.
3. Use a capable vehicle diagnostic tool to read the stored WCM sensor IDs, slot labels and DTC state without clearing or programming anything. Separately capture OBDium's optional four raw identifier records during the same session.
4. Compare the known IDs with each four-byte record in received and reversed byte order, preserving leading zeros. A consistent, independently supported representation and unique correspondence across the records are required before assigning ID semantics. Compare the RF IDs with the WCM's registered IDs to detect possible duplicates, missing registrations or mismatches. A failed or ambiguous match remains unverified.
5. Establish diagnostic slot-to-wheel mapping independently; a record number is not proof of its physical position. Do not infer active fault state, battery condition, freshness or sensor health from unknown bits or repeated records.

Keep raw sensor IDs, VINs and full owner-specific transcripts out of the repository. Use synthetic fixtures for any later regression tests. This hardware note does not alter profile matching, diagnostic allowlists, the optional research checkbox, PSI/kPa display or any runtime behavior. Relearn and programming are outside the scope of this branch's research.

### References

- [Schrader 33500 product information](https://www.rockauto.com/en/moreinfo.php?pk=7194864)
- [Schrader 33500-4 listing](https://www.oreillyauto.com/detail/c/ez-sensor/engine-sensors---emissions/tire-pressure-monitoring-sensors--tpms-/tpms-sensor/73e18401d74f/schrader-ez-sensor-tpms-sensor/sch2/335004/v/a/6589/automotive-car-1976-american-motors-matador) (product specifications only, not vehicle fitment)
- [Schrader TPMS Academy: Program vs. Relearn](https://www.schradertpms.com/sites/default/files/2024-10/TPMS_Best_Practices.pdf)
- [2014 Compass 2.4L WCM C1504 diagnostic test](https://lemon-manuals.la/Jeep/2014/Compass%20Latitude%2C%202.4L%20Eng%20VIN%20B%2C%20AWD%2C%20Automatic%20CVT%20Trans/Repair%20and%20Diagnosis%20%28Single%20Page%29/Accessories%20%26%20Equipment/Anti-Theft%20Systems/%28Wireless%20Control%20Module%20%28WCM%29%20-%20Electrical%20Diagnostics%29/DTC%20Troubleshooting/C1504-Tire%20Pressure%20Sensor%204%20Internal/Diagnostic%20Test/) (indexed excerpt; Latitude variant)

## Phase 5: automatic candidate identifier reporting

The existing opt-in WCM reads remain the only identifier requests. The panel now displays candidate TPMS identifier records in received hexadecimal byte order and unsigned big-endian decimal, counts distinct returned values and flags repeated raw values without declaring duplicate installed sensor IDs. The actual ID semantics, byte order and slot association are unverified. Zero and all-ones values remain raw observations rather than presumed empty slots. Missing or malformed data is unavailable. No manufacturer or model is inferred from a serial prefix or owner-reported hardware. No verified WCM manufacturer field has been established; manufacturer detection is not an immediate goal. No manual input, new requests, sensorId assignments, writes or relearn operations. Synthetic frontend logic tests: node frontend/tests/tpms-identifiers.test.mjs. The vehicle runtime test remains pending.

## Phase 5: registration prerequisites and identifier change observation

The 2014 Compass 2.4L Latitude service information documents automatic learning after a stationary period exceeding 20 minutes and a continuous drive above 15 mph for at least 10 minutes, or registration with a TPM-RKE analyzer and diagnostic scan tool. The premium system uses a distinct localization process. See [sensor installation](https://lemon-manuals.la/Jeep/2014/Compass%20Latitude%2C%202.4L%20Eng%20VIN%20B%2C%20AWD%2C%20Automatic%20CVT%20Trans/Repair%20and%20Diagnosis%20%28Single%20Page%29/Accessories%20%26%20Equipment/Warning%20Systems/Tires%20%26%20Wheels%20%28Service%20Information%29/Tire%20Pressure%20Monitoring/Sensor%2C%20Tire%20Pressure%20Monitoring%20%28TPM%29/Installation/Installation/). A [2008 Compass X431 example](https://www.car-auto-repair.com/jeep-compass-2008-tmps-programming-by-launch-x431/) shows direct ID entry, but does not establish the 2014 wire protocol. The exact 05026218AQ registration command, ID semantics, byte order and wheel/slot mapping remain unverified. No registration or relearn command is implemented or enabled. Confirm exact firmware applicability and obtain independently verified read definitions and a supported TPMS-only registration procedure before implementing writes on a separate branch. No guessed write counterparts, security access, key programming, or generic memory operations.

Consecutive complete opt-in scans on the same connection now compare raw identifiers by local identifier number automatically. No manual input or persistence. Missing or malformed identifiers, failed normal scan, loss of pressure agreement, skipped opt-in or connection change discard the baseline. A changed record is not proof of successful registration; an unchanged one is not proof of failure. For a future actual sensor replacement, use private before/after read-only captures taken while safely parked, compare to known newly installed sensor identity and independently verified registered IDs, then confirm functioning pressures and faults. Do not perform a replacement simply to test the software. No new vehicle traffic. Synthetic frontend comparison assertions cover changes, swaps, invalid and incomplete baselines and snapshot independence. Rust catalog test explicitly rejects promoting any Compass candidate into a confirmed SensorId read. Build and live validation pending.

## Phase 6: manufacturer-confirmed WCM calibration variant

The [Stellantis wiTECH Fed World report, 2025-08-08, p. 71](https://kb.fcawitech.com/assets/FedWorldReport.pdf#page=71) identifies calibration 05026218AQ as the 2014–2016 MK Compass/Patriot North American 315 MHz base TPM WCM, with 05026218AR as its listed successor. The premium 315 MHz LIN variant is 05026216AQ (successor 05026216AR). This reference matches the part number in the complete live identification response. It establishes the calibration's intended configuration, not the make/model of an individual installed wheel sensor or the actual transmitted RF waveform. The frontend labels only the exact previously guarded AQ part; it does not extend live compatibility to AR, premium calibrations, Patriot or other model years.

The [2014 service description](https://lemon-manuals.la/Jeep/2014/Compass%20Latitude%2C%202.4L%20Eng%20VIN%20B%2C%20AWD%2C%20Automatic%20CVT%20Trans/Repair%20and%20Diagnosis%20%28Single%20Page%29/Accessories%20%26%20Equipment/Warning%20Systems/Tires%20%26%20Wheels%20%28Service%20Information%29/Tire%20Pressure%20Monitoring/Description/Description/) distinguishes the four-road-wheel base system from the premium system's three localization transponders. Retain numbered sensor records, not inferred physical wheel positions. There is no evidence supporting a fifth live identifier request for this calibration. The [2014 C0077 diagnostic procedure](https://lemon-manuals.la/Jeep/2014/Compass%20Latitude%2C%202.4L%20Eng%20VIN%20B%2C%20AWD%2C%20Automatic%20CVT%20Trans/Repair%20and%20Diagnosis%20%28Single%20Page%29/Accessories%20%26%20Equipment/Anti-Theft%20Systems/%28Wireless%20Control%20Module%20%28WCM%29%20-%20Electrical%20Diagnostics%29/DTC%20Troubleshooting/C0077-%20Low%20Tire%20Pressure/Diagnostic%20Test/) names the scan-tool function "Program Tire Sensor ID w/TPM Tool" under WCM miscellaneous functions and places stored sensor identification in WCM Data Display. The service documentation does not specify local identifiers, message payloads or write authorization. Continue seeking an independently documented TPMS read definition or an authorized read-only Data Display capture for the exact base calibration. Do not infer a write counterpart from a read LID.

The listed [TSB 08-043-16, April 15, 2016](https://static.nhtsa.gov/odi/tsbs/2016/MC-10215085-9999.pdf) addresses starting and immobilizer-related symptoms; it does not establish a remedy for C1504 or a TPMS registration protocol. No firmware update is proposed. Live scan allowlists, write restrictions, and candidate ID semantics are unchanged. Frontend runtime validation remains pending.

### Phase 6: independent scan-tool support and remaining evidence gap

The [Appcar DiagFCA Compass MK compatibility page](https://appcar-diagfca.com/en/supported-vehicles/jeep-compass-mk/) explicitly lists a TPMS Sensor ID procedure for the 2007–2017 platform, with coverage varying by model year and trim. Its [2019-05-14 v1.6.0.2 release notes](https://appcar-diagfca.com/en/changelog/) identify WCM TPMS sensor ID programming as a new feature. The [JScan MK module matrix](https://jscan.net/jeep-patrion-compass-mk-modules/) independently lists WCM diagnostic support. These references establish commercial support for the general operation, not its exact applicability to calibration 05026218AQ or the diagnostic byte sequence.

The [2014 Compass/Patriot workshop manual index](https://www.jdmfsm.info/Auto/Other/Jeep/Jeep%20Compass%20Patriot%20MK/2014%20Compass%20Patriot%20MK%20Factory%20Service%20Manual/) is an additional reference lead. Indexed 2014 C0077 and C1504 diagnostic excerpts describe comparison of stored sensor IDs against independently read sensor IDs, and individual sensor fault fields. Direct access to those indexed LEMON manual pages failed during this research; do not treat the excerpts as complete procedures.

The related open-source Grand Cherokee WCM research explicitly leaves its four-byte 21 30–34 records unidentified, including a possible non-TPMS interpretation. It cannot substantiate a Compass sensor-ID mapping or a registration command. No additional raw requests are justified by these references.

**Next evidence gate:** obtain a supported diagnostic tool's read-only WCM Data Display result for the exact Compass calibration, with the four registered sensor IDs and the corresponding diagnostic read definitions or an authorized TPMS-only read trace. Alternatively, an independently read replacement sensor ID and documented normal automatic relearn may provide before/after evidence if a sensor is actually being replaced. Do not replace a sensor solely for research. Until evidence resolves the candidate record semantics, keep them unclassified, do not map them to wheels, and do not enable registration. No runtime changes in this research update.

### Phase 6: exclude later-generation Compass signal definitions

The public OBDb Jeep-Compass signal set at revision b4ff137dada071ce1feec21d41aba207ff6a086c contains four 32-bit tire sensor ID definitions. Inspection of the [source definitions](https://github.com/OBDb/Jeep-Compass/blob/b4ff137dada071ce1feec21d41aba207ff6a086c/signalsets/v3/default.json) shows that each has a model-year filter starting in 2017. The corresponding [2014 command-support test file](https://github.com/OBDb/Jeep-Compass/blob/b4ff137dada071ce1feec21d41aba207ff6a086c/tests/test_cases/2014/command_support.yaml) lists all four under unsupported commands for their target ECU. These are not suitable definitions for the 2014 MK WCM, and the database does not independently resolve the meaning of our local identifier records. Do not import the later-generation addresses or requests into the live profile.

The independently published [2007 MK C1504 factory diagnostic procedure](https://jdmfsm.info/Auto/Other/Jeep/Jeep%20Compass%20Patriot%20MK/2007%20Compass%20Patriot%20MK%20Factory%20Service%20Manual/site/d/tire-pressure-monitoring-electrical-diagnosis-diagnosis-and-testing-c1-4.html) and the indexed [2014 Compass TPM verification procedure](https://lemon-manuals.la/Jeep/2014/Compass%20Latitude%2C%202.4L%20Eng%20VIN%20B%2C%20AWD%2C%20Automatic%20CVT%20Trans/Repair%20and%20Diagnosis/Body%20%26%20Frame/Door%20Locks/%28Wireless%20Control%20Module%20%28WCM%29%20-%20Electrical%20Diagnostics%29/Standard%20Procedure/TPM%20Verification/Diagnostic%20Test/) support the existence of an independent sensor-ID comparison/registration procedure, but not its exact on-wire messages. A supported WCM Data Display trace or an exact applicable documented TPMS diagnostic definition remains the evidence gate. No new read or write requests, no changes to live behavior, and no further speculative UI work are needed to address this gap.

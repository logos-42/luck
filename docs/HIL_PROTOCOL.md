# HIL bridge protocol (draft, Phase 3)

Status: the software-side hardware contract (deterministic simulator, calibration,
fault injection) is implemented. A physical serial/UART/I2C/SPI bridge is not
implemented in this repository yet; this document fixes the protocol a bridge
should implement so the runtime and a future bridge cannot drift apart.

## Framing

- UTF-8, one request/response per line, `\n` terminated.
- Fields are separated by a single space; values are ASCII numbers (`n`, `n/d`,
  or decimal) or quoted strings without newlines.
- Every request has an id; responses must echo it. The bridge is single-writer
  per connection.

```text
REQ <id> OPEN <profile>
RESP <id> OK <handle>
REQ <id> WRITE <handle> <channel> <value>
RESP <id> OK <bytes>
REQ <id> READ <handle> <channel>
RESP <id> OK <value>
REQ <id> STEP <handle> <dt>
RESP <id> OK <value>
REQ <id> CALIBRATE <handle> <gain> <offset>
RESP <id> OK 1
REQ <id> FAULT <handle> <kind>
RESP <id> OK 1
REQ <id> CLOSE <handle>
RESP <id> OK 1
```

Errors use `RESP <id> ERR <code> <message>`; codes include `bad_request`,
`not_found`, `safety`, `fault`, `timeout`, `io`, and `unsupported`.

## Mapping to the simulator contract

- `OPEN` accepts the profile name; `gravity-field-sim` is the reference
  simulator profile. Unknown profiles are `unsupported`.
- `WRITE` only accepts `setpoint` with a real value in `[-1, 1]`; otherwise
  `safety`. The bridge must not silently clamp a setpoint.
- `READ` supports `field`, `raw_field`, `setpoint`, `saturated`, `gain`,
  `offset`, `fault`, and `fault_code`.
- `STEP` accepts `dt` in `(0, 1]`; faults `timeout`, `disconnect`, and
  `bad_checksum` must produce `ERR fault`/`ERR timeout`, not a stale value.
- `CALIBRATE` sets a nonzero real gain and real offset.
- `FAULT` accepts `none`, `timeout`, `disconnect`, `bad_checksum`, `saturation`.

## Failure rules

- Invalid handle, channel, range, or profile is an error; never ignore it.
- A disconnected/timed-out request returns an error; no automatic retry in the
  runtime. The caller decides whether a retry is safe.
- Calibration and fault state are bridge/device state; the runtime does not
  assume persistence across reconnects unless the bridge profile says so.
- Record the profile name, calibration, raw samples, and residuals in the
  experiment record; a simulator assertion is not a physical result.

## Next implementation step

Implement a bridge process that maps this protocol to a real transport and add a
loopback conformance suite that runs the same cases as `examples/hw_sim.lk`
against both the simulator and the bridge.

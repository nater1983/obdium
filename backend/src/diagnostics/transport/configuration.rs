//! Phase 3b foundation: deterministic, offline configuration transactions.
//! No real serial adapter implements the exchange interface yet.
//! A negotiated protocol number is NOT proof of a known configuration.
//! Keep protocol, bitrate, flow-control mode, timing and extended-address
//! settings unchanged; their provenance must be established before use.

use super::{reply_line, TransportError};

/// The deliberately limited subset of settings this transaction may change.
/// Both addresses are standard (11-bit) CAN IDs. None for receive means
/// automatic/default filtering, NOT an arbitrary custom mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CanSettings {
    pub(crate) tx_id: u16,
    pub(crate) rx_id: Option<u16>,
    pub(crate) echo: bool,
    pub(crate) linefeeds: bool,
    pub(crate) headers: bool,
    pub(crate) spaces: bool,
    pub(crate) dlc: bool,
    pub(crate) auto_format: bool,
    pub(crate) auto_flow: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConfigurationPlan {
    apply: Vec<String>,
    restore: Vec<String>,
}

impl ConfigurationPlan {
    /// Only an explicitly known baseline is acceptable. This constructor
    /// cannot discover settings from ATDPN or VIN; the future transport
    /// owner must establish and track the baseline before calling it.
    pub(crate) fn new(
        baseline: Option<CanSettings>,
        requested: CanSettings,
    ) -> Result<Self, TransportError> {
        let baseline = baseline.ok_or(TransportError::UnknownConfiguration)?;
        for config in [baseline, requested] {
            if config.tx_id > 0x7ff || config.rx_id.is_some_and(|id| id > 0x7ff) {
                return Err(TransportError::InvalidConfiguration);
            }
        }
        Ok(Self {
            apply: commands(baseline, requested),
            restore: commands(requested, baseline),
        })
    }
}

fn toggle(commands: &mut Vec<String>, prefix: &str, from: bool, to: bool) {
    if from != to {
        commands.push(format!("{prefix}{}", u8::from(to)));
    }
}

/// Apply the receive filter after the transmit header: changing a header
/// may affect default filtering. An unchanged explicit filter is reissued
/// when the header changes. The same rule applies when restoring.
fn commands(from: CanSettings, to: CanSettings) -> Vec<String> {
    let mut result = Vec::new();
    toggle(&mut result, "ATE", from.echo, to.echo);
    toggle(&mut result, "ATL", from.linefeeds, to.linefeeds);
    toggle(&mut result, "ATH", from.headers, to.headers);
    toggle(&mut result, "ATS", from.spaces, to.spaces);
    toggle(&mut result, "ATD", from.dlc, to.dlc);
    toggle(&mut result, "ATCAF", from.auto_format, to.auto_format);
    toggle(&mut result, "ATCFC", from.auto_flow, to.auto_flow);
    if from.tx_id != to.tx_id {
        result.push(format!("ATSH{:03X}", to.tx_id));
    }
    if from.rx_id != to.rx_id || from.tx_id != to.tx_id {
        result.push(match to.rx_id {
            Some(id) => format!("ATCRA{id:03X}"),
            None => "ATCRA".to_owned(),
        });
    }
    result
}

/// A future exclusive session can implement this interface. A successful
/// exchange must consume exactly one complete prompt-terminated reply.
/// Invalidate must prevent ALL subsequent I/O on the uncertain connection.
/// This module intentionally provides no production implementation.
pub(crate) trait ConfigurationChannel {
    fn exchange(&mut self, command: &str) -> Result<String, TransportError>;
    fn invalidate(&mut self);
}

fn apply<C: ConfigurationChannel>(
    channel: &mut C,
    commands: &[String],
) -> Result<(), TransportError> {
    for command in commands {
        let response = channel.exchange(command)?;
        if reply_line(&response, command)? != "OK" {
            return Err(TransportError::UnexpectedReply);
        }
    }
    Ok(())
}

/// Exercise configuration and restoration without issuing any ECU request.
/// On ambiguous or failed acknowledgement, do not send more commands.
/// The owner must discard the connection and establish a new baseline.
/// In particular, an OK response is not independent hardware readback.
pub(crate) fn configuration_round_trip<C: ConfigurationChannel>(
    channel: &mut C,
    plan: &ConfigurationPlan,
) -> Result<(), TransportError> {
    if let Err(error) = apply(channel, &plan.apply) {
        channel.invalidate();
        return Err(error);
    }
    if let Err(error) = apply(channel, &plan.restore) {
        channel.invalidate();
        return Err(TransportError::RestorationFailed(format!("{error:?}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASELINE: CanSettings = CanSettings {
        tx_id: 0x7df,
        rx_id: None,
        echo: false,
        linefeeds: false,
        headers: true,
        spaces: true,
        dlc: false,
        auto_format: true,
        auto_flow: true,
    };
    const RAW: CanSettings = CanSettings {
        tx_id: 0x600,
        rx_id: Some(0x500),
        auto_format: false,
        auto_flow: false,
        ..BASELINE
    };

    #[derive(Default)]
    struct Mock {
        sent: Vec<String>,
        fail_at: Option<usize>,
        reply: Option<&'static str>,
        invalidated: bool,
    }

    impl ConfigurationChannel for Mock {
        fn exchange(&mut self, command: &str) -> Result<String, TransportError> {
            assert!(!self.invalidated);
            self.sent.push(command.to_owned());
            if self.fail_at == Some(self.sent.len()) {
                return self.reply.map(str::to_owned).ok_or(TransportError::Timeout);
            }
            Ok(format!("{command}\rOK"))
        }

        fn invalidate(&mut self) {
            self.invalidated = true;
        }
    }

    #[test]
    fn requires_known_standard_address_baseline() {
        assert_eq!(ConfigurationPlan::new(None, RAW),
            Err(TransportError::UnknownConfiguration));
        let invalid = CanSettings { tx_id: 0x800, ..RAW };
        assert_eq!(ConfigurationPlan::new(Some(BASELINE), invalid),
            Err(TransportError::InvalidConfiguration));
        let invalid = CanSettings { rx_id: Some(0x800), ..BASELINE };
        assert_eq!(ConfigurationPlan::new(Some(invalid), RAW),
            Err(TransportError::InvalidConfiguration));
    }

    #[test]
    fn exact_apply_and_restore_order() {
        let plan = ConfigurationPlan::new(Some(BASELINE), RAW).unwrap();
        let mut channel = Mock::default();
        configuration_round_trip(&mut channel, &plan).unwrap();
        assert_eq!(channel.sent, [
            "ATCAF0", "ATCFC0", "ATSH600", "ATCRA500",
            "ATCAF1", "ATCFC1", "ATSH7DF", "ATCRA",
        ]);
        assert!(!channel.invalidated);
    }

    #[test]
    fn unchanged_configuration_sends_nothing() {
        let plan = ConfigurationPlan::new(Some(BASELINE), BASELINE).unwrap();
        let mut channel = Mock::default();
        configuration_round_trip(&mut channel, &plan).unwrap();
        assert!(channel.sent.is_empty());
    }

    #[test]
    fn header_change_reasserts_explicit_filter() {
        let baseline = CanSettings { rx_id: Some(0x500), ..BASELINE };
        let requested = CanSettings { tx_id: 0x600, ..baseline };
        let plan = ConfigurationPlan::new(Some(baseline), requested).unwrap();
        assert_eq!(plan.apply, ["ATSH600", "ATCRA500"]);
        assert_eq!(plan.restore, ["ATSH7DF", "ATCRA500"]);
    }

    #[test]
    fn every_apply_failure_invalidates_without_further_io() {
        let plan = ConfigurationPlan::new(Some(BASELINE), RAW).unwrap();
        for fail_at in 1..=plan.apply.len() {
            for reply in [None, Some("?"), Some("OK\rNO DATA"), Some("NOT OK")] {
                let mut channel = Mock { fail_at: Some(fail_at), reply, ..Mock::default() };
                assert!(configuration_round_trip(&mut channel, &plan).is_err());
                assert!(channel.invalidated);
                assert_eq!(channel.sent.len(), fail_at);
            }
        }
    }

    #[test]
    fn every_restore_failure_invalidates_without_further_io() {
        let plan = ConfigurationPlan::new(Some(BASELINE), RAW).unwrap();
        for fail_at in plan.apply.len() + 1..=plan.apply.len() + plan.restore.len() {
            let mut channel = Mock { fail_at: Some(fail_at), ..Mock::default() };
            assert!(matches!(configuration_round_trip(&mut channel, &plan),
                Err(TransportError::RestorationFailed(_))));
            assert!(channel.invalidated);
            assert_eq!(channel.sent.len(), fail_at);
        }
    }
}

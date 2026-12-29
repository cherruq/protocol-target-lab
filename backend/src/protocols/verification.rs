use super::{
    bfd::bfd_peer::verification::BfdVerification,
    config::ProtocolConfig,
    dhcp::dhcp_server::verification::DhcpVerification,
    dicom::dicom_scp::verification::DicomVerification,
    dlt645::dlt645_meter::verification::Dlt645Verification,
    dns::dns_server::verification::DnsVerification,
    ftp::ftp_server::verification::FtpVerification,
    http::http_server::verification::HttpVerification,
    iec101::iec101_slave::verification::Iec101Verification,
    iec104::iec104_server::verification::Iec104Verification,
    igmp::igmp_member::verification::IgmpVerification,
    lldp::lldp_agent::verification::LldpVerification,
    mail::{imap_server::ImapVerification, pop_server::PopVerification},
    modbus::{
        modbus_ascii_server::ModbusAsciiVerification,
        modbus_rtu_over_tcp_server::ModbusRtuOverTcpVerification,
        modbus_rtu_server::ModbusRtuVerification, modbus_tcp_server::ModbusTcpVerification,
    },
    mpls::mpls_icmp_echo_responder::verification::MplsVerification,
    mqtt::mqtt_broker::verification::MqttVerification,
    mqtt_sn::mqtt_sn_gateway::verification::MqttSnVerification,
    ntp::{ntp_server::NtpVerification, sntp_server::SntpVerification},
    profinet::profinet_target::verification::ProfinetVerification,
    rip::{rip_v1_router::RipV1Verification, rip_v2_router::RipV2Verification},
    rtcp::rtcp_receiver::verification::RtcpVerification,
    rtp::rtp_receiver::verification::RtpVerification,
    smtp::smtp_server::verification::SmtpVerification,
    soap::soap_server::verification::SoapVerification,
    telnet::telnet_server::verification::TelnetVerification,
    vxlan::vxlan_arp_responder::verification::VxlanVerification,
};
use crate::{shared::managed::ManagedVerification, storage::Settings, testing::TestRun};
use anyhow::Result;
use serde_json::Value;

macro_rules! managed_verifications {
    ($($variant:ident => $verifier:ty),+ $(,)?) => {
        pub fn validate_request(config: &ProtocolConfig, request: &Value) -> Result<()> {
            match config {
                $(ProtocolConfig::$variant(c) => <$verifier as ManagedVerification>::validate(c, request),)+
            }
        }
        pub fn cleanup_timeout_secs(config: &ProtocolConfig) -> u64 {
            match config {
                $(ProtocolConfig::$variant(_) => <$verifier as ManagedVerification>::CLEANUP_TIMEOUT_SECS,)+
            }
        }
        pub async fn preflight_request(
            config: &ProtocolConfig,
            settings: &Settings,
            request: &Value,
            metadata: &Value,
            resource: &Value,
            image: &str,
            deployment: &str,
        ) -> Result<()> {
            match config {
                $(ProtocolConfig::$variant(c) => {
                    <$verifier as ManagedVerification>::preflight_with_settings(c, settings, request, metadata, resource, image, deployment).await
                })+
            }
        }
        pub enum Verification {
            $($variant($verifier),)+
        }
        impl Verification {
            pub async fn prepare(
                run: &TestRun,
                settings: &Settings,
                deployment: &str,
                image: &str,
                args: &mut Vec<String>,
            ) -> Result<Self> {
                match &run.applied_config {
                    $(ProtocolConfig::$variant(c) => {
                        Ok(Self::$variant(<$verifier as ManagedVerification>::prepare_with_settings(c, settings, run, deployment, image, args).await?))
                    })+
                }
            }
            pub fn limits(&self) -> (u64, u64) {
                match self {
                    $(Self::$variant(_) => <$verifier as ManagedVerification>::LIMITS,)+
                }
            }
            pub fn stderr_limit(&self) -> usize {
                match self {
                    $(Self::$variant(_) => <$verifier as ManagedVerification>::STDERR_LIMIT,)+
                }
            }
            pub fn strict_stderr(&self) -> bool {
                match self {
                    $(Self::$variant(_) => <$verifier as ManagedVerification>::STRICT_STDERR,)+
                }
            }
            pub fn parse_progress_line(
                &self,
                run: &TestRun,
                line: &[u8],
                previous: Option<&Value>,
            ) -> Result<Option<Value>> {
                match (self, &run.applied_config) {
                    $((Self::$variant(state), ProtocolConfig::$variant(c)) => {
                        state.parse_progress_line(c, run, line, previous)
                    })+
                    _ => unreachable!(),
                }
            }
            pub async fn confirm(
                self,
                run: &TestRun,
                settings: &Settings,
                deployment: &str,
                target: &[Value],
                report: &mut Value,
            ) {
                match (self, &run.applied_config) {
                    $((Self::$variant(state), ProtocolConfig::$variant(c)) => {
                        state.confirm_with_settings(c, settings, run, deployment, target, report).await;
                    })+
                    _ => unreachable!(),
                }
            }
        }
    };
}

managed_verifications! {
    Http => HttpVerification,
    Bfd => BfdVerification,
    Dlt645 => Dlt645Verification,
    Rtp => RtpVerification,
    Rtcp => RtcpVerification,
    Telnet => TelnetVerification,
    MqttSn => MqttSnVerification,
    Dns => DnsVerification,
    Mqtt => MqttVerification,
    Iec104 => Iec104Verification,
    Iec101 => Iec101Verification,
    Vxlan => VxlanVerification,
    Igmp => IgmpVerification,
    Mpls => MplsVerification,
    Profinet => ProfinetVerification,
    Soap => SoapVerification,
    Smtp => SmtpVerification,
    Ftp => FtpVerification,
    Dicom => DicomVerification,
    ModbusTcp => ModbusTcpVerification,
    ModbusRtuOverTcp => ModbusRtuOverTcpVerification,
    ModbusRtu => ModbusRtuVerification,
    ModbusAscii => ModbusAsciiVerification,
    Ntp => NtpVerification,
    Sntp => SntpVerification,
    Lldp => LldpVerification,
    Dhcp => DhcpVerification,
    RipV1 => RipV1Verification,
    RipV2 => RipV2Verification,
    Pop => PopVerification,
    Imap => ImapVerification,
}

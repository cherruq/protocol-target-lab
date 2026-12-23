use super::{
    bfd::bfd_peer::verification::BfdVerification, config::ProtocolConfig,
    dlt645::dlt645_meter::verification::Dlt645Verification,
    dns::dns_server::verification::DnsVerification,
    http::http_server::verification::HttpVerification,
    iec101::iec101_slave::verification::Iec101Verification,
    iec104::iec104_server::verification::Iec104Verification,
    mqtt::mqtt_broker::verification::MqttVerification,
    mqtt_sn::mqtt_sn_gateway::verification::MqttSnVerification,
    rtcp::rtcp_receiver::verification::RtcpVerification,
    rtp::rtp_receiver::verification::RtpVerification,
    telnet::telnet_server::verification::TelnetVerification,
    vxlan::vxlan_arp_responder::verification::VxlanVerification,
};
use crate::{shared::managed::ManagedVerification, testing::TestRun};
use anyhow::Result;
use serde_json::Value;

macro_rules! managed_verifications {
    ($($variant:ident => $verifier:ty),+ $(,)?) => {
        pub fn validate_request(config: &ProtocolConfig, request: &Value) -> Result<()> {
            match config {
                $(ProtocolConfig::$variant(c) => <$verifier as ManagedVerification>::validate(c, request),)+
            }
        }
        pub async fn preflight_request(
            config: &ProtocolConfig,
            request: &Value,
            metadata: &Value,
            resource: &Value,
            image: &str,
            deployment: &str,
        ) -> Result<()> {
            match config {
                $(ProtocolConfig::$variant(c) => {
                    <$verifier as ManagedVerification>::preflight(c, request, metadata, resource, image, deployment).await
                })+
            }
        }
        pub enum Verification {
            $($variant($verifier),)+
        }
        impl Verification {
            pub async fn prepare(
                run: &TestRun,
                deployment: &str,
                image: &str,
                args: &mut Vec<String>,
            ) -> Result<Self> {
                match &run.applied_config {
                    $(ProtocolConfig::$variant(c) => {
                        Ok(Self::$variant(<$verifier as ManagedVerification>::prepare(c, run, deployment, image, args).await?))
                    })+
                }
            }
            pub fn limits(&self) -> (u64, u64) {
                match self {
                    $(Self::$variant(_) => <$verifier as ManagedVerification>::LIMITS,)+
                }
            }
            pub async fn confirm(
                self,
                run: &TestRun,
                deployment: &str,
                target: &[Value],
                report: &mut Value,
            ) {
                match (self, &run.applied_config) {
                    $((Self::$variant(state), ProtocolConfig::$variant(c)) => {
                        state.confirm(c, run, deployment, target, report).await;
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
}

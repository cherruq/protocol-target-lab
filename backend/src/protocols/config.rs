use super::{
    bfd::bfd_peer::config::BfdConfig,
    dhcp::dhcp_server::config::DhcpConfig,
    dicom::dicom_scp::config::DicomConfig,
    dlt645::dlt645_meter::config::Dlt645Config,
    dns::dns_server::config::DnsConfig,
    ftp::ftp_server::config::FtpConfig,
    http::http_server::config::HttpConfig,
    iec101::iec101_slave::config::Iec101Config,
    iec104::iec104_server::config::Iec104Config,
    igmp::igmp_member::config::IgmpConfig,
    lldp::lldp_agent::config::LldpConfig,
    mail::{imap_server::ImapConfig, pop_server::PopConfig},
    modbus::{
        modbus_ascii_server::ModbusAsciiConfig, modbus_rtu_over_tcp_server::ModbusRtuOverTcpConfig,
        modbus_rtu_server::ModbusRtuConfig, modbus_tcp_server::ModbusTcpConfig,
    },
    mpls::mpls_icmp_echo_responder::config::MplsConfig,
    mqtt::mqtt_broker::config::MqttConfig,
    mqtt_sn::mqtt_sn_gateway::config::MqttSnConfig,
    ntp::{ntp_server::NtpConfig, sntp_server::SntpConfig},
    profinet::profinet_target::config::ProfinetConfig,
    rip::{rip_v1_router::RipV1Config, rip_v2_router::RipV2Config},
    rtcp::rtcp_receiver::config::RtcpConfig,
    rtp::rtp_receiver::config::RtpConfig,
    smtp::smtp_server::config::SmtpConfig,
    soap::soap_server::config::SoapConfig,
    telnet::telnet_server::config::TelnetConfig,
    vxlan::vxlan_arp_responder::config::VxlanConfig,
};
use crate::{
    framework::Failure,
    shared::managed::{ManagedConfig, StartPlan},
    storage::Settings,
};
use anyhow::Result;
use serde::Serialize;
use serde_json::Value;

macro_rules! managed_configs {
    ($($variant:ident => $ty:ty),+ $(,)?) => {
        #[derive(Clone, Debug, PartialEq)]
        pub enum ProtocolConfig {
            $($variant($ty),)+
        }
        $(
            impl From<$ty> for ProtocolConfig {
                fn from(config: $ty) -> Self {
                    Self::$variant(config)
                }
            }
        )+
        impl Serialize for ProtocolConfig {
            fn serialize<S: serde::Serializer>(
                &self,
                serializer: S,
            ) -> std::result::Result<S::Ok, S::Error> {
                match self {
                    $(Self::$variant(config) => config.serialize(serializer),)+
                }
            }
        }
        impl ProtocolConfig {
            pub fn deserialize_for(role_id: &str, value: Value) -> Result<Self> {
                match role_id {
                    $(id if id == <$ty as ManagedConfig>::ROLE_ID => {
                        Ok(Self::$variant(serde_json::from_value(value).map_err(|error| Failure::invalid_input(error.to_string()))?))
                    })+
                    _ => Err(Failure::invalid_input(role_id)),
                }
            }
            pub fn role_id(&self) -> &'static str {
                match self {
                    $(Self::$variant(_) => <$ty as ManagedConfig>::ROLE_ID,)+
                }
            }
            pub fn validate(&self) -> Result<()> {
                match self {
                    $(Self::$variant(config) => <$ty as ManagedConfig>::validate(config),)+
                }
            }
            pub fn patch(&self, value: Value) -> Result<Self> {
                match self {
                    $(Self::$variant(config) => Ok(Self::$variant(<$ty as ManagedConfig>::patch(config, value)?)),)+
                }
            }
            #[cfg(test)]
            pub fn connection(&self) -> Value {
                match self {
                    $(Self::$variant(config) => config.connection(),)+
                }
            }
            pub fn connection_with_context(
                &self,
                settings: &Settings,
                deployment: &str,
                instance: &str,
            ) -> Result<Value> {
                match self {
                    $(Self::$variant(config) => config.connection_with_context(settings, deployment, instance),)+
                }
            }
            pub fn verification(&self) -> Value {
                match self {
                    $(Self::$variant(config) => config.verification(),)+
                }
            }
            pub fn matches_resource(&self, value: &Value) -> bool {
                match self {
                    $(Self::$variant(config) => config.matches_resource(value),)+
                }
            }
            pub fn service_args(&self, image: String, args: &mut Vec<String>) -> Result<()> {
                match self {
                    $(Self::$variant(config) => config.service_args(image, args),)+
                }
            }
            pub async fn probe_with_settings(
                &self,
                settings: &Settings,
                deployment: &str,
                instance: &str,
                source_id: &str,
            ) -> Result<()> {
                match self {
                    $(Self::$variant(config) => config.probe_with_settings(settings, deployment, instance, source_id).await,)+
                }
            }
            pub async fn preflight_start(
                &self,
                settings: &Settings,
                deployment: &str,
                instance: &str,
                own: Option<&Self>,
                own_id: Option<&str>,
            ) -> Result<()> {
                match self {
                    $(Self::$variant(config) => {
                        let previous = match own {
                            Some(Self::$variant(value)) => Some(value),
                            _ => None,
                        };
                        config.preflight_start(settings, deployment, instance, previous, own_id).await
                    })+
                }
            }
            pub async fn prepare_start(
                &self,
                settings: &Settings,
                deployment: &str,
                instance: &str,
                previous: Option<&Self>,
            ) -> Result<StartPlan> {
                match self {
                    $(Self::$variant(config) => {
                        let old = match previous {
                            Some(Self::$variant(value)) => Some(value),
                            _ => None,
                        };
                        config.prepare_start(settings, deployment, instance, old).await
                    })+
                }
            }
            pub async fn after_start_ready(
                &self,
                settings: &Settings,
                deployment: &str,
                instance: &str,
            ) -> Result<()> {
                match self {
                    $(Self::$variant(config) => config.after_start_ready(settings, deployment, instance).await,)+
                }
            }
            pub async fn on_start_failure(
                &self,
                settings: &Settings,
                deployment: &str,
                instance: &str,
            ) -> Result<()> {
                match self {
                    $(Self::$variant(config) => config.on_start_failure(settings, deployment, instance).await,)+
                }
            }
            pub async fn cleanup_after_stop(
                &self,
                settings: &Settings,
                deployment: &str,
                instance: &str,
            ) -> Result<()> {
                match self {
                    $(Self::$variant(config) => config.cleanup_after_stop(settings, deployment, instance).await,)+
                }
            }
            pub async fn reconcile_running(
                &self,
                settings: &Settings,
                deployment: &str,
                instance: &str,
                source_id: &str,
            ) -> Result<()> {
                match self {
                    $(Self::$variant(config) => config.reconcile_running(settings, deployment, instance, source_id).await,)+
                }
            }
        }
    };
}

managed_configs! {
    Http => HttpConfig,
    Bfd => BfdConfig,
    Dlt645 => Dlt645Config,
    Rtp => RtpConfig,
    Rtcp => RtcpConfig,
    Telnet => TelnetConfig,
    MqttSn => MqttSnConfig,
    Dns => DnsConfig,
    Mqtt => MqttConfig,
    Iec104 => Iec104Config,
    Iec101 => Iec101Config,
    Vxlan => VxlanConfig,
    Igmp => IgmpConfig,
    Mpls => MplsConfig,
    Profinet => ProfinetConfig,
    Soap => SoapConfig,
    Smtp => SmtpConfig,
    Ftp => FtpConfig,
    Dicom => DicomConfig,
    ModbusTcp => ModbusTcpConfig,
    ModbusRtuOverTcp => ModbusRtuOverTcpConfig,
    ModbusRtu => ModbusRtuConfig,
    ModbusAscii => ModbusAsciiConfig,
    Ntp => NtpConfig,
    Sntp => SntpConfig,
    Lldp => LldpConfig,
    Dhcp => DhcpConfig,
    RipV1 => RipV1Config,
    RipV2 => RipV2Config,
    Pop => PopConfig,
    Imap => ImapConfig,
}

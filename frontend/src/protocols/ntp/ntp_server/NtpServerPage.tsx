import "../common/style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import NtpServerWorkspace from "../common/NtpServerWorkspace";
import {
  isNtpServerConfig,
  sameNtpServerConfig,
  validateNtpServerConfig,
  type NtpServerSpec,
} from "../common/ntp-config.ts";

const SPEC: NtpServerSpec = {
  displayName: "NTP Server",
  profile: "ntp",
  rfcLabel: "RFC 5905 NTPv4",
  scheme: "ntp",
  defaultPort: 123,
  path: "ntp-udp",
  overviewGuideId: "ntp_server.overview",
};

function NtpWorkspace(
  props: Omit<Parameters<typeof NtpServerWorkspace>[0], "spec">,
) {
  return <NtpServerWorkspace spec={SPEC} {...props} />;
}

export default managedPage(
  NtpWorkspace,
  isNtpServerConfig,
  sameNtpServerConfig,
  validateNtpServerConfig,
);

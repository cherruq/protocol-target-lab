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
  displayName: "SNTP Server",
  profile: "sntp",
  rfcLabel: "RFC 4330 SNTPv4",
  scheme: "sntp",
  defaultPort: 123,
  path: "sntp-udp",
  overviewGuideId: "sntp_server.overview",
};

function SntpWorkspace(
  props: Omit<Parameters<typeof NtpServerWorkspace>[0], "spec">,
) {
  return <NtpServerWorkspace spec={SPEC} {...props} />;
}

export default managedPage(
  SntpWorkspace,
  isNtpServerConfig,
  sameNtpServerConfig,
  validateNtpServerConfig,
);

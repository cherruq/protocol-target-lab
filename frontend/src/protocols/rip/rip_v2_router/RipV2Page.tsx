import "../common/style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import RipWorkspace from "../common/RipWorkspace";
import {
  isRipConfig,
  sameRipConfig,
  validateRipConfig,
  type RipConfig,
  type RipSpec,
} from "../common/rip-config.ts";

const SPEC: RipSpec = {
  roleId: "rip_v2_router",
  displayName: "RIPv2 Router",
  ripVersion: 2,
  supportsAuth: true,
  rfcLabel: "RFC 2453 RIPv2",
  modeLabel: "mode multicast (224.0.0.9)",
  observerPort: 18093,
  path: "rip-v2",
  configGuideId: "rip_v2_router.configuration",
  verificationGuideId: "rip_v2_router.verification",
};

function RipV2Workspace(
  props: Omit<Parameters<typeof RipWorkspace>[0], "spec">,
) {
  return <RipWorkspace spec={SPEC} {...props} />;
}

export default managedPage<RipConfig>(
  RipV2Workspace,
  (value): value is RipConfig => isRipConfig(SPEC, value),
  (a, b) => sameRipConfig(SPEC, a, b),
  (config) => validateRipConfig(SPEC, config),
);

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
  roleId: "rip_v1_router",
  displayName: "RIPv1 Router",
  ripVersion: 1,
  supportsAuth: false,
  rfcLabel: "RFC 1058 RIPv1",
  modeLabel: "mode broadcast",
  observerPort: 18092,
  path: "rip-v1",
  configGuideId: "rip_v1_router.configuration",
  verificationGuideId: "rip_v1_router.verification",
};

function RipV1Workspace(
  props: Omit<Parameters<typeof RipWorkspace>[0], "spec">,
) {
  return <RipWorkspace spec={SPEC} {...props} />;
}

export default managedPage<RipConfig>(
  RipV1Workspace,
  (value): value is RipConfig => isRipConfig(SPEC, value),
  (a, b) => sameRipConfig(SPEC, a, b),
  (config) => validateRipConfig(SPEC, config),
);

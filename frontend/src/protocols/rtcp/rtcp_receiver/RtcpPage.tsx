import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import RtcpWorkspace from "./RtcpWorkspace";
import {
  isRtcpConfig,
  sameRtcpConfig,
  validateRtcpConfig,
} from "./rtcp-config.ts";

export default managedPage(
  RtcpWorkspace,
  isRtcpConfig,
  sameRtcpConfig,
  validateRtcpConfig,
);

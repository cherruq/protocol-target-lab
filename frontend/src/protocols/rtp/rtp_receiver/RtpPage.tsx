import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import RtpWorkspace from "./RtpWorkspace";
import {
  isRtpConfig,
  sameRtpConfig,
  validateRtpConfig,
} from "./rtp-config.ts";

export default managedPage(
  RtpWorkspace,
  isRtpConfig,
  sameRtpConfig,
  validateRtpConfig,
);

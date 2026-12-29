import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import FtpWorkspace from "./FtpWorkspace";
import {
  isFtpConfig,
  sameFtpConfig,
  validateFtpConfig,
} from "./ftp-config.ts";

export default managedPage(
  FtpWorkspace,
  isFtpConfig,
  sameFtpConfig,
  validateFtpConfig,
);

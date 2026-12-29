import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import SmtpWorkspace from "./SmtpWorkspace";
import {
  isSmtpConfig,
  sameSmtpConfig,
  validateSmtpConfig,
} from "./smtp-config.ts";

export default managedPage(
  SmtpWorkspace,
  isSmtpConfig,
  sameSmtpConfig,
  validateSmtpConfig,
);

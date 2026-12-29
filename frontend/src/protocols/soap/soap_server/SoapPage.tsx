import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import SoapWorkspace from "./SoapWorkspace";
import {
  isSoapConfig,
  sameSoapConfig,
  validateSoapConfig,
} from "./soap-config.ts";

export default managedPage(
  SoapWorkspace,
  isSoapConfig,
  sameSoapConfig,
  validateSoapConfig,
);

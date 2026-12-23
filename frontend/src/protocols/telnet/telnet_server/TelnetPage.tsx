import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import TelnetWorkspace from "./TelnetWorkspace";
import {
  isTelnetConfig,
  sameTelnetConfig,
  validateTelnetConfig,
} from "./telnet-config.ts";

export default managedPage(
  TelnetWorkspace,
  isTelnetConfig,
  sameTelnetConfig,
  validateTelnetConfig,
);

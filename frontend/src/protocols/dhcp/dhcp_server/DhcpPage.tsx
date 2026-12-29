import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import View from "./DhcpWorkspace";
import {
  isDhcpConfig,
  sameDhcpConfig,
  validateDhcpConfig,
} from "./dhcp-config.ts";

export default managedPage(
  View,
  isDhcpConfig,
  sameDhcpConfig,
  validateDhcpConfig,
);

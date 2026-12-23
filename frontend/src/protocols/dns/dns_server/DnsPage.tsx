import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import DnsWorkspace from "./DnsWorkspace";
import {
  isDnsConfig,
  sameDnsConfig,
  validateDnsConfig,
} from "./dns-config.ts";

export default managedPage(
  DnsWorkspace,
  isDnsConfig,
  sameDnsConfig,
  validateDnsConfig,
);

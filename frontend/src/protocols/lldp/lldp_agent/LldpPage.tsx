import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import View from "./LldpWorkspace";
import {
  isLldpConfig,
  sameLldpConfig,
  validateLldpConfig,
} from "./lldp-config.ts";

export default managedPage(
  View,
  isLldpConfig,
  sameLldpConfig,
  validateLldpConfig,
);

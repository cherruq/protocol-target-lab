import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import View from "./IgmpWorkspace";
import {
  isIgmpConfig,
  sameIgmpConfig,
  validateIgmpConfig,
} from "./igmp-config.ts";

export default managedPage(
  View,
  isIgmpConfig,
  sameIgmpConfig,
  validateIgmpConfig,
);

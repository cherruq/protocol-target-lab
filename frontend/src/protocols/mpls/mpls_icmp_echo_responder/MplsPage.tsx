import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import View from "./MplsWorkspace";
import {
  isMplsConfig,
  sameMplsConfig,
  validateMplsConfig,
} from "./mpls-config.ts";

export default managedPage(
  View,
  isMplsConfig,
  sameMplsConfig,
  validateMplsConfig,
);

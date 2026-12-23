import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import View from "./VxlanWorkspace";
import {
  isVxlanConfig,
  sameVxlanConfig,
  validateVxlanConfig,
} from "./vxlan-config.ts";

export default managedPage(
  View,
  isVxlanConfig,
  sameVxlanConfig,
  validateVxlanConfig,
);

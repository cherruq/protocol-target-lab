import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import View from "./ProfinetWorkspace";
import {
  isProfinetConfig,
  sameProfinetConfig,
  validateProfinetConfig,
} from "./profinet-config.ts";

export default managedPage(
  View,
  isProfinetConfig,
  sameProfinetConfig,
  validateProfinetConfig,
);

import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import View from "./HttpServerWorkspace";
import { isHttpConfig, sameGeneratedConfig, validateConfig } from "./config";
export default managedPage(
  View,
  isHttpConfig,
  sameGeneratedConfig,
  validateConfig,
);

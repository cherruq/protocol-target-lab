import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import View from "./BfdWorkspace";
import { isBfdConfig, sameBfdConfig, validateBfdConfig } from "./bfd-config";
export default managedPage(View, isBfdConfig, sameBfdConfig, validateBfdConfig);

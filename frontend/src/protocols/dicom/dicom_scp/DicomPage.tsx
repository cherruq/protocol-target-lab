import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import DicomWorkspace from "./DicomWorkspace";
import {
  isDicomConfig,
  sameDicomConfig,
  validateDicomConfig,
} from "./dicom-config.ts";

export default managedPage(
  DicomWorkspace,
  isDicomConfig,
  sameDicomConfig,
  validateDicomConfig,
);

import { test } from "node:test";
import assert from "node:assert/strict";
import {
  dicomCaseLabels,
  dicomDefaults,
  dicomDescription,
  isDicomConfig,
  sameDicomConfig,
  validAeTitle,
  validateDicomConfig,
} from "../dicom-config.ts";

test("defaults and valid TLS/strict-AE configs pass strict shape and validation checks", () => {
  assert.equal(isDicomConfig(dicomDefaults), true);
  assert.doesNotThrow(() => validateDicomConfig(dicomDefaults));

  const tlsConfig = {
    ...dicomDefaults,
    port: 11112,
    ae_title: "MY SCP 01",
    require_called_ae: true,
    tls_enabled: true,
    maximum_associations: 1,
    maximum_pdu_size: 32768,
    max_dataset_bytes: 524288,
    response_mode: "store_out_of_resources" as const,
  };
  assert.equal(isDicomConfig(tlsConfig), true);
  assert.doesNotThrow(() => validateDicomConfig(tlsConfig));
  assert.equal(sameDicomConfig(dicomDefaults, { ...dicomDefaults }), true);
  assert.equal(sameDicomConfig(dicomDefaults, tlsConfig), false);
  assert.match(dicomDescription(dicomDefaults), /:104\b/);
  assert.match(dicomDescription(tlsConfig), /^dicom\+tls:\/\//);
  assert.equal(validAeTitle("PLAB_SCP"), true);
  assert.equal(validAeTitle("A"), true);
  assert.equal(validAeTitle("MY SCP 01"), true);
});

test("invalid fields, extra properties, bad AE titles and out-of-range bounds are rejected", () => {
  assert.equal(isDicomConfig({ ...dicomDefaults, extra: true }), false);

  for (const invalid of [
    { ...dicomDefaults, bind_ip: "224.0.0.1" },
    { ...dicomDefaults, bind_ip: "255.255.255.255" },
    { ...dicomDefaults, bind_ip: "not-an-ip" },
    { ...dicomDefaults, port: 0 },
    { ...dicomDefaults, port: 70000 },
    { ...dicomDefaults, ae_title: "" },
    { ...dicomDefaults, ae_title: " LEADING" },
    { ...dicomDefaults, ae_title: "TRAILING " },
    { ...dicomDefaults, ae_title: "BAD\\SLASH" },
    { ...dicomDefaults, ae_title: "BAD\tCTRL" },
    { ...dicomDefaults, ae_title: "TOO_LONG_AE_TITLE" },
    { ...dicomDefaults, maximum_associations: 0 },
    { ...dicomDefaults, maximum_associations: 65 },
    { ...dicomDefaults, maximum_pdu_size: 4095 },
    { ...dicomDefaults, maximum_pdu_size: 131073 },
    { ...dicomDefaults, max_dataset_bytes: 4095 },
    { ...dicomDefaults, max_dataset_bytes: 4194305 },
  ]) {
    assert.throws(() => validateDicomConfig(invalid));
  }
});

test("case labels resolve from the bundled guidance catalog", () => {
  for (const key of ["C_ECHO", "C_STORE", "C_FIND", "AE_REJECT", "ALL"]) {
    const label = dicomCaseLabels[key];
    assert.ok(label && label !== "说明暂不可用", `missing label for ${key}`);
  }
});

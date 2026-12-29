import { test } from "node:test";
import assert from "node:assert/strict";
import {
  isSoapConfig,
  sameSoapConfig,
  soapCaseLabels,
  soapDefaults,
  soapDescription,
  validateSoapConfig,
  validServicePath,
} from "../soap-config.ts";

test("defaults and valid TLS/mode configs pass strict shape and validation checks", () => {
  assert.equal(isSoapConfig(soapDefaults), true);
  assert.doesNotThrow(() => validateSoapConfig(soapDefaults));

  const tlsConfig = {
    ...soapDefaults,
    tls_enabled: true,
    tls_port: 8443,
    service_path: "/services/soap",
    soap_version: "1.2" as const,
    response_mode: "soap_fault" as const,
  };
  assert.equal(isSoapConfig(tlsConfig), true);
  assert.doesNotThrow(() => validateSoapConfig(tlsConfig));
  assert.equal(sameSoapConfig(soapDefaults, { ...soapDefaults }), true);
  assert.equal(sameSoapConfig(soapDefaults, tlsConfig), false);
  assert.match(soapDescription(soapDefaults), /8080/);
  assert.match(soapDescription(tlsConfig), /8443/);
  assert.equal(validServicePath("/"), true);
  assert.equal(validServicePath("/v1/soap.asmx"), true);
});

test("invalid fields, extra properties, port collisions, and unsafe paths are rejected", () => {
  assert.equal(isSoapConfig({ ...soapDefaults, extra: true }), false);

  for (const invalid of [
    { ...soapDefaults, bind_ip: "224.0.0.1" },
    { ...soapDefaults, bind_ip: "255.255.255.255" },
    { ...soapDefaults, bind_ip: "not-an-ip" },
    { ...soapDefaults, port: 0 },
    { ...soapDefaults, port: 70000 },
    { ...soapDefaults, tls_port: 0 },
    { ...soapDefaults, tls_enabled: true, port: 8080, tls_port: 8080 },
    { ...soapDefaults, service_path: "soap" },
    { ...soapDefaults, service_path: "/soap/" },
    { ...soapDefaults, service_path: "/../soap" },
    { ...soapDefaults, service_path: "/soap?wsdl" },
    { ...soapDefaults, max_connections: 0 },
    { ...soapDefaults, max_connections: 129 },
    { ...soapDefaults, max_body_bytes: 512 },
    { ...soapDefaults, max_body_bytes: 1048577 },
  ]) {
    assert.throws(() => validateSoapConfig(invalid));
  }
});

test("case labels resolve from the bundled guidance catalog", () => {
  for (const key of ["WSDL", "SOAP11", "SOAP12", "FAULT", "TLS", "ALL"]) {
    const label = soapCaseLabels[key];
    assert.ok(label && label !== "说明暂不可用", `missing label for ${key}`);
  }
});

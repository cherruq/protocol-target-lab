import { guideText } from "./protocol-description.ts";
import { arpClientBudget, type ArpClientConfig } from "./arp-client-config";

export function ArpClientBudgetNotice({
  config,
  draft = false,
}: {
  config: ArpClientConfig;
  draft?: boolean;
}) {
  let budget;
  try {
    budget = arpClientBudget(config);
  } catch {
    return draft ? (
      <p className="field-help">{guideText("arp-client.configuration.arpclientconfigform.001")}</p>
    ) : null;
  }
  return (
    <div className="test-config-notice">
      <strong>
        {draft ? guideText("arp-client.configuration.arpclientconfigform.002") : guideText("arp-client.configuration.arpclientconfigform.003")}{guideText("arp-client.configuration.arpclientconfigform.004")}{(budget.total_ms / 1000).toFixed(3)}{guideText("arp-client.configuration.arpclientconfigform.005")}</strong>
      <p>
        {budget.testable
          ? guideText("arp-client.configuration.arpclientconfigform.006")
          : `${budget.reason}${guideText("arp-client.configuration.arpclientconfigform.007")}`}{" "}{guideText("arp-client.configuration.arpclientconfigform.008")}</p>
    </div>
  );
}

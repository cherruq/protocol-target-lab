import { guideText } from "../../../framework/protocol-description.ts";
import {
  utf8ByteLength,
  type MqttSnConfig,
  type PredefinedTopic,
} from "./mqtt-sn-config.ts";

export default function MqttSnConfigForm({
  config,
  onChange,
  disabled,
}: {
  config: MqttSnConfig;
  onChange: (config: MqttSnConfig) => void;
  disabled: boolean;
}) {
  function changeTopic(index: number, update: Partial<PredefinedTopic>) {
    onChange({
      ...config,
      predefined_topics: config.predefined_topics.map((topic, i) =>
        i === index ? { ...topic, ...update } : topic,
      ),
    });
  }

  return (
    <>
      <div className="mqtt-sn-stack-note">
        <strong>固定原生绑定与容器边界</strong>
        <p>
          网关 UDP 固定监听 <code>{config.bind_ip}</code>；同容器私有 Broker
          固定仅监听 <code>{config.broker_host}</code>（环回 TCP）。
        </p>
        <p>{guideText("mqtt_sn.overview.summary")}</p>
      </div>
      <div className="field-row">
        <label htmlFor="mqtt-sn-port">
          主 UDP 端口
          <input
            id="mqtt-sn-port"
            type="number"
            min="1"
            max="65535"
            step="1"
            value={Number.isFinite(config.port) ? config.port : ""}
            onChange={(event) =>
              onChange({ ...config, port: event.currentTarget.valueAsNumber })
            }
            required
            disabled={disabled}
          />
        </label>
        <label htmlFor="mqtt-sn-gateway-id">
          网关 ID（Gateway ID）
          <input
            id="mqtt-sn-gateway-id"
            type="number"
            min="1"
            max="255"
            step="1"
            value={Number.isFinite(config.gateway_id) ? config.gateway_id : ""}
            onChange={(event) =>
              onChange({
                ...config,
                gateway_id: event.currentTarget.valueAsNumber,
              })
            }
            required
            disabled={disabled}
          />
        </label>
      </div>
      <div className="field-row">
        <label htmlFor="mqtt-sn-group">
          发现组播地址
          <input
            id="mqtt-sn-group"
            value={config.discovery_group}
            onChange={(event) =>
              onChange({ ...config, discovery_group: event.target.value })
            }
            required
            disabled={disabled}
            autoComplete="off"
            spellCheck={false}
          />
          <span className="field-help">
            IPv4 组播地址（224.0.0.0～239.255.255.255）。
          </span>
        </label>
        <label htmlFor="mqtt-sn-discovery-port">
          发现 UDP 端口
          <input
            id="mqtt-sn-discovery-port"
            type="number"
            min="1"
            max="65535"
            step="1"
            value={
              Number.isFinite(config.discovery_port)
                ? config.discovery_port
                : ""
            }
            onChange={(event) =>
              onChange({
                ...config,
                discovery_port: event.currentTarget.valueAsNumber,
              })
            }
            required
            disabled={disabled}
          />
          <span className="field-help">须与主 UDP 端口不同。</span>
        </label>
      </div>
      <label htmlFor="mqtt-sn-broker-port">
        私有 Broker TCP 端口
        <input
          id="mqtt-sn-broker-port"
          type="number"
          min="1"
          max="65535"
          step="1"
          value={Number.isFinite(config.broker_port) ? config.broker_port : ""}
          onChange={(event) =>
            onChange({
              ...config,
              broker_port: event.currentTarget.valueAsNumber,
            })
          }
          required
          disabled={disabled}
        />
        <span className="field-help">
          固定仅 127.0.0.1 TCP；不隐式占用 1883，可与 UDP 使用相同端口数字。
        </span>
      </label>

      <div className="mqtt-sn-topics-heading">
        <h3>预定义主题映射</h3>
        <span>{config.predefined_topics.length} / 16 条</span>
      </div>
      <p className="field-help">
        {guideText("mqtt_sn.configuration.predefined_topics")}
      </p>
      <div className="mqtt-sn-topics">
        {config.predefined_topics.map((item, index) => (
          <fieldset className="mqtt-sn-topic-card" key={index} disabled={disabled}>
            <legend>预定义主题 #{index + 1}</legend>
            <div className="mqtt-sn-topic-fields">
              <label htmlFor={`mqtt-sn-topic-id-${index}`}>
                主题 ID（1～65534）
                <input
                  id={`mqtt-sn-topic-id-${index}`}
                  type="number"
                  min="1"
                  max="65534"
                  step="1"
                  value={Number.isFinite(item.topic_id) ? item.topic_id : ""}
                  onChange={(event) =>
                    changeTopic(index, {
                      topic_id: event.currentTarget.valueAsNumber,
                    })
                  }
                  required
                />
              </label>
              <label htmlFor={`mqtt-sn-topic-name-${index}`}>
                主题名称
                <input
                  id={`mqtt-sn-topic-name-${index}`}
                  value={item.topic}
                  onChange={(event) =>
                    changeTopic(index, { topic: event.target.value })
                  }
                  required
                  autoComplete="off"
                  spellCheck={false}
                />
                <span className="field-help">
                  {utf8ByteLength(item.topic)} / 128 字节
                </span>
              </label>
            </div>
            <button
              className="button"
              type="button"
              disabled={disabled || config.predefined_topics.length <= 1}
              onClick={() =>
                onChange({
                  ...config,
                  predefined_topics: config.predefined_topics.filter(
                    (_, i) => i !== index,
                  ),
                })
              }
            >
              删除主题
            </button>
          </fieldset>
        ))}
      </div>
      <div className="mqtt-sn-topic-actions">
        <button
          className="button"
          type="button"
          disabled={disabled || config.predefined_topics.length >= 16}
          onClick={() => {
            const used = new Set(
              config.predefined_topics.map((topic) => topic.topic_id),
            );
            let id = 1;
            while (used.has(id)) id++;
            onChange({
              ...config,
              predefined_topics: [
                ...config.predefined_topics,
                { topic_id: id, topic: "" },
              ],
            });
          }}
        >
          新增预定义主题
        </button>
      </div>
      <div className="mqtt-sn-summary-note">
        <p>{guideText("mqtt_sn.runtime.supervision")}</p>
      </div>
    </>
  );
}

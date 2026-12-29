import { useEffect, useState } from "react";
import { apiRequest } from "./role-api";

type GuidanceItem = {
  id: string;
  topic: string;
  text: string;
  choice?: { group: string; value: string };
};
type GuidanceSection = { id: string; title: string; items: GuidanceItem[] };
type Description = {
  role_id: string;
  name: string;
  sections: GuidanceSection[];
  notes?: string[];
};

export default function RoleGuidance({ role }: { role: string }) {
  const [description, setDescription] = useState<Description | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    let disposed = false;
    setDescription(null);
    setError("");
    void apiRequest<Description>(
      `/api/protocols/${encodeURIComponent(role)}/description`,
    )
      .then((value) => {
        if (value.role_id !== role) throw new Error("说明与当前角色不一致。");
        if (!disposed) setDescription(value);
      })
      .catch((cause: Error) => {
        if (!disposed) setError(cause.message);
      });
    return () => {
      disposed = true;
    };
  }, [role]);

  return (
    <section className="panel guidance-panel" aria-labelledby={`${role}-guidance`}>
      <div className="panel-heading">
        <h2 id={`${role}-guidance`}>协议说明</h2>
      </div>
      {error && (
        <p className="inline-error" role="alert">
          无法读取协议说明：{error}
        </p>
      )}
      {!description && !error && <p className="muted">正在读取统一协议说明…</p>}
      {description?.sections.map((section) =>
        section.items.length ? (
          <details
            className="guidance-section"
            key={section.id}
            open={section.id === "overview"}
          >
            <summary className="guidance-summary">
              <span>{section.title}</span>
              <span className="guidance-count">{section.items.length} 项</span>
            </summary>
            <dl
              className={`guidance-list ${section.items.length === 1 ? "is-single" : ""}`}
            >
              {section.items.map((item) => {
                const duplicateHeading =
                  section.items.length === 1 &&
                  item.topic.trim() === section.title.trim();
                return (
                  <div className="guidance-item" key={item.id}>
                    <dt className={duplicateHeading ? "sr-only" : undefined}>
                      {item.topic}
                    </dt>
                    <dd>{item.text}</dd>
                  </div>
                );
              })}
            </dl>
          </details>
        ) : null,
      )}
      {description?.notes && description.notes.length > 0 && (
        <div className="guidance-notes">
          {description.notes.map((note) => (
            <p className="field-help" key={note}>
              {note}
            </p>
          ))}
        </div>
      )}
    </section>
  );
}

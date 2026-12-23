import { useState } from "react";
import { invokeRole } from "../../../framework/role-api";

export default function ReadingPanel({role, initial}: {role: string; initial: number}) {
  const [input, setInput] = useState(String(initial));
  const [output, setOutput] = useState("");
  const [busy, setBusy] = useState(false);
  async function run(op: string) {
    setBusy(true);
    try {
      const result = await invokeRole(role, op, op === "start" ? Number(input) : null);
      setOutput(JSON.stringify(result));
    } catch (error) {
      setOutput((error as Error).message);
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="panel">
      <label>Value <input type="number" min="0" max="255" required value={input}
        onChange={event => setInput(event.target.value)} /></label>
      {["start", "status", "logs", "stop"].map(op =>
        <button key={op} className="button" disabled={busy || (op === "start" && !input)}
          onClick={() => void run(op)}>{op}</button>)}
      <output style={{overflowWrap: "anywhere"}}>{output}</output>
    </section>
  );
}

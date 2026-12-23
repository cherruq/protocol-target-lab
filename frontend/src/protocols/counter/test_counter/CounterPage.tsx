import { useState } from "react";
import { invokeRole } from "../../../framework/role-api";
import type { PageProps } from "../../../framework/page";
export default function CounterPage({ descriptor }: PageProps) {
  const [value, setValue] = useState(0);
  async function call(op: string, input: number | null) {
    setValue(await invokeRole<number>(descriptor.role_id, op, input));
  }
  return (
    <section>
      <output>{value}</output>
      <button onClick={() => void call("add", 3)}>Add three</button>
      <button onClick={() => void call("total", null)}>Read total</button>
    </section>
  );
}

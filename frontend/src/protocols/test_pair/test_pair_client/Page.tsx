import type { PageProps } from "../../../framework/page";
import ReadingPanel from "../common/ReadingPanel";

export default function Page({ descriptor }: PageProps) {
  return <ReadingPanel role={descriptor.role_id} initial={7} />;
}

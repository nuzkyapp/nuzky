import { ReelsPick } from '../../src/ReelsPick';
import { useTabEnd } from '../../src/Screen';

export default function Reels() {
  return <ReelsPick bottom={useTabEnd(84)} />;
}

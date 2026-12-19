import { PixelParrot } from "../../overlay/PixelParrot";

const NAME = "Parrot";
const EDITION = "TEMPO";

/** The sidebar logo: the pixel parrot next to the "Parrot TEMPO" wordmark. */
const ParrotTempoLogo = ({ className = "" }: { className?: string }) => (
  <div
    className={`flex items-center gap-2 ${className}`}
    role="img"
    aria-label={`${NAME} Tempo`}
  >
    {/* Sprite pixels at 2 screen pixels each, so the parrot stays crisp. */}
    <PixelParrot className="w-[36px] h-[32px] shrink-0" />
    <div className="flex flex-col leading-none" aria-hidden="true">
      <span className="text-[20px] leading-none font-black tracking-tight text-[#4f9f2b] dark:text-logo-primary">
        {NAME}
      </span>
      <span className="mt-0.5 text-[13px] leading-none font-bold tracking-[0.12em] text-[#2f6b1a] dark:text-[#c4f2a2]">
        {EDITION}
      </span>
    </div>
  </div>
);

export default ParrotTempoLogo;

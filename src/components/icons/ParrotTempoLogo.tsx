import { PixelParrot } from "../../overlay/PixelParrot";

const NAME = "Parrot";
const EDITION = "TEMPO";

// Sprite pixels at 2 screen pixels each (3 when large), so the parrot stays
// crisp.
const SIZES = {
  normal: {
    gap: "gap-2",
    parrot: "w-[36px] h-[32px]",
    name: "text-[20px]",
    edition: "mt-0.5 text-[13px]",
  },
  large: {
    gap: "gap-3",
    parrot: "w-[54px] h-[48px]",
    name: "text-[30px]",
    edition: "mt-1 text-[19px]",
  },
};

/** The logo: the pixel parrot next to the "Parrot TEMPO" wordmark. The
 * sidebar shows it at its normal size, onboarding shows it large. */
const ParrotTempoLogo = ({
  className = "",
  large = false,
}: {
  className?: string;
  large?: boolean;
}) => {
  const size = large ? SIZES.large : SIZES.normal;
  return (
    <div
      className={`flex items-center ${size.gap} ${className}`}
      role="img"
      aria-label={`${NAME} Tempo`}
    >
      <PixelParrot className={`${size.parrot} shrink-0`} />
      <div className="flex flex-col leading-none" aria-hidden="true">
        <span
          className={`${size.name} leading-none font-black tracking-tight text-[#4f9f2b] dark:text-logo-primary`}
        >
          {NAME}
        </span>
        <span
          className={`${size.edition} leading-none font-bold tracking-[0.12em] text-[#2f6b1a] dark:text-[#c4f2a2]`}
        >
          {EDITION}
        </span>
      </div>
    </div>
  );
};

export default ParrotTempoLogo;

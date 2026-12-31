import React from "react";

interface Props {
  size?: number;
  className?: string;
}

/**
 * Official ClipFlow brand mark (Play + Precision Cut Spark).
 */
export const BrandLogo: React.FC<Props> = ({ size = 36, className = "" }) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 64 64"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    className={className}
    aria-hidden="true"
  >
    <defs>
      <linearGradient id="clipflowBrandGrad" x1="6" y1="6" x2="58" y2="58" gradientUnits="userSpaceOnUse">
        <stop offset="0%" stopColor="#7C3AED" />
        <stop offset="55%" stopColor="#4F46E5" />
        <stop offset="100%" stopColor="#2563EB" />
      </linearGradient>
      <linearGradient id="clipflowPlayGrad" x1="22" y1="16" x2="48" y2="46" gradientUnits="userSpaceOnUse">
        <stop offset="0%" stopColor="#FFFFFF" stopOpacity="0.98" />
        <stop offset="100%" stopColor="#E0E7FF" stopOpacity="0.92" />
      </linearGradient>
    </defs>
    <rect x="4" y="4" width="56" height="56" rx="16" fill="url(#clipflowBrandGrad)" />
    <rect x="6" y="6" width="52" height="52" rx="14" stroke="#FFFFFF" strokeOpacity="0.22" strokeWidth="1.5" />
    <path
      d="M24 19.5C24 17.8 25.85 16.75 27.3 17.62L46.1 28.92C47.5 29.77 47.5 31.83 46.1 32.68L27.3 43.98C25.85 44.85 24 43.8 24 42.1V19.5Z"
      fill="url(#clipflowPlayGrad)"
    />
    <path d="M17 47L47 17" stroke="#A5F3FC" strokeWidth="2.6" strokeLinecap="round" strokeOpacity="0.88" />
    <circle cx="47" cy="17" r="3.2" fill="#38BDF8" />
  </svg>
);

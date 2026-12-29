/** The mark of `public/incular.svg`, in the color of the text around it. */
export function Logo({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 32 32"
      fill="currentColor"
      aria-hidden="true"
      className={className}
    >
      <path d="M7 2h9a5 5 0 0 1 5 5v2.2h-5A6.8 6.8 0 0 0 9.2 16v5H7a5 5 0 0 1-5-5V7a5 5 0 0 1 5-5ZM11 17.27L23.73 30H16a5 5 0 0 1-5-5ZM11.13 14.86L26.14 29.87A5 5 0 0 0 28.13 28.9L12.1 12.87A5 5 0 0 0 11.13 14.86ZM13.46 11.69L29.31 27.54A5 5 0 0 0 29.99 25.27L15.73 11.01A5 5 0 0 0 13.46 11.69ZM18.27 11L30 22.73V16a5 5 0 0 0-5-5Z" />
    </svg>
  );
}

const rows = (count: number) => Array.from({ length: count }, (_, index) => index);

export function ListSkeleton({ label }: { label: string }) {
  return (
    <div className="cp-skeletons cp-list__skeletons" role="status">
      <span className="cp-sr-only">{label}</span>
      {rows(5).map((row) => (
        <span key={row} className="cp-skeleton-row" aria-hidden="true">
          <span className="cp-skeleton" data-shape="tile" />
          <span className="cp-skeleton-row__text"><span className="cp-skeleton" /><span className="cp-skeleton" data-size="small" /></span>
        </span>
      ))}
    </div>
  );
}

export function ResumeSkeleton({ label }: { label: string }) {
  return (
    <div className="cp-skeletons cp-resume__skeletons" role="status">
      <span className="cp-sr-only">{label}</span>
      {rows(4).map((row) => (
        <span key={row} className="cp-skeleton-row" aria-hidden="true">
          <span className="cp-skeleton" data-shape="icon" />
          <span className="cp-skeleton-row__text"><span className="cp-skeleton" /><span className="cp-skeleton" data-size="small" /></span>
        </span>
      ))}
    </div>
  );
}

export function FeedSkeleton({ label }: { label: string }) {
  return (
    <div className="cp-skeletons cp-feed__skeletons" role="status">
      <span className="cp-sr-only">{label}</span>
      {rows(2).map((row) => (
        <span key={row} className="cp-feed__skeleton-turn" aria-hidden="true">
          <span className="cp-skeleton" data-shape="bubble" />
          <span className="cp-skeleton-row__text"><span className="cp-skeleton" /><span className="cp-skeleton" /><span className="cp-skeleton" data-size="small" /></span>
        </span>
      ))}
    </div>
  );
}

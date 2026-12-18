/** The Up next island: the next VLC playlist tracks, big when it has the centre and small at the side. */
export function QueueBig({ names }: { names: string[] }) {
  return (
    <div className="queue big">
      <div className="q-head">
        <span>Up next</span>
        <span className="q-count">{names.length === 1 ? "1 track" : `${names.length} tracks`}</span>
      </div>
      <ol className="q-list">
        {names.map((n, i) => (
          <li key={`${i}-${n}`}>
            <span className="q-num">{i + 1}</span>
            <span className="q-name">{n}</span>
          </li>
        ))}
      </ol>
    </div>
  );
}

export function QueueMini({ names }: { names: string[] }) {
  return (
    <div className="queue mini">
      <div className="q-label">Up next</div>
      <div className="q-first">{names[0]}</div>
      {names.length > 1 && <div className="q-more">+{names.length - 1} more</div>}
    </div>
  );
}

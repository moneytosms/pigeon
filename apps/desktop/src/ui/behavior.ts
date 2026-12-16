export function typeaheadIndex<T extends { label: string; disabled?: boolean }>(
  items: T[],
  query: string,
  start: number,
) {
  const needle = query.toLocaleLowerCase();
  for (let step = 1; step <= items.length; step++) {
    const index = (start + step) % items.length;
    if (
      !items[index].disabled &&
      items[index].label.toLocaleLowerCase().startsWith(needle)
    )
      return index;
  }
  return start;
}
export function placePopover(
  anchor: {
    left: number;
    right: number;
    top: number;
    bottom: number;
    width: number;
  },
  viewport: { width: number; height: number },
  size: { width: number; height: number },
  gap = 4,
) {
  const width = Math.min(size.width, viewport.width - 16),
    left = Math.max(8, Math.min(anchor.left, viewport.width - width - 8));
  const below = viewport.height - anchor.bottom - gap,
    above = anchor.top - gap,
    flip = size.height > below && above > below;
  const height = Math.max(0, Math.min(size.height, flip ? above : below));
  return {
    left,
    top: flip ? Math.max(8, anchor.top - gap - height) : anchor.bottom + gap,
    width,
    height,
    flip,
  };
}

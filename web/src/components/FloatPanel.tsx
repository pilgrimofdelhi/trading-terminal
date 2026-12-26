/** What the settings windows beside a chart share (an indicator's, a drawing's, the info box's, an alert line's): the
 *  header they are dragged by, with the title and the cross, and Cancel and Ok at the foot. lib/float-window places them;
 *  their look is `.dsettings` in styles.css. */
import { tl } from '../lib/i18n';
import { Icon } from '../lib/icons';

export function FloatHead(props: { title: string; drag(e: PointerEvent): void; onCancel(): void }) {
  return (
    <header onPointerDown={(e) => props.drag(e)}>
      <span class="title">{props.title}</span>
      <button class="x" data-tip="Cancel (esc)" aria-label={tl('Cancel')} onClick={() => props.onCancel()}>
        <Icon name="close" size={16} />
      </button>
    </header>
  );
}

export function FloatActs(props: { onCancel(): void; onOk(): void }) {
  return (
    <>
      <span class="spacer" />
      <button class="dbtn" onClick={() => props.onCancel()}>
        {tl('Cancel')}
      </button>
      <button class="dbtn primary" onClick={() => props.onOk()}>
        {tl('Ok')}
      </button>
    </>
  );
}

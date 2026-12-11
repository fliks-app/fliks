import { Pipe, PipeTransform } from '@angular/core';
import { mediaAcquisitionFacts, type AcquisitionFacts, type CardAcquisition } from '../acquisition/acquisition-view';

/** A related title's or a recommendation's acquisition facts; null from a server that sends no state. */
@Pipe({ name: 'cardAcquisition' })
export class CardAcquisitionPipe implements PipeTransform {
  transform(m: Partial<CardAcquisition> & { id: number }, anyFile: boolean): AcquisitionFacts | null {
    return m.type && m.monitored !== undefined ? mediaAcquisitionFacts(m as CardAcquisition, anyFile) : null;
  }
}

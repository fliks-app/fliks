import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { describe, expect, it } from 'vitest';
import type { AcquisitionView } from '../../utils/acquisition-status';
import { AcquisitionStepperComponent } from './acquisition-stepper';

describe('AcquisitionStepperComponent', () => {
  it('spins the active step glyph', () => {
    TestBed.configureTestingModule({ imports: [AcquisitionStepperComponent], providers: [provideTranslateService()] });
    const fixture = TestBed.createComponent(AcquisitionStepperComponent);
    fixture.componentRef.setInput('view', { step: 0, stepState: 'active' } as AcquisitionView);
    fixture.detectChanges();
    const svg = fixture.nativeElement.querySelector('svg') as SVGElement;
    expect(svg.classList).toContain('animate-spin');
    expect(svg.classList).toContain('size-3.5');
  });
});

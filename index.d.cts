import * as api from './dist/index.cjs';

declare const compare: typeof api.compare & typeof api;

declare namespace compare {
  export type CompareInput = api.CompareInput;
  export type CompareOutput = api.CompareOutput;
}

export = compare;

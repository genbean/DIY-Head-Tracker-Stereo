import sys, onnxruntime as ort
from ai_edge_litert.interpreter import Interpreter
for p in sys.argv[1:]:
    print("==", p)
    if p.endswith(".onnx"):
        s = ort.InferenceSession(p, providers=["CPUExecutionProvider"])
        for i in s.get_inputs(): print("  in ", i.name, i.shape, i.type)
        for o in s.get_outputs(): print("  out", o.name, o.shape, o.type)
    else:
        it = Interpreter(model_path=p); it.allocate_tensors()
        for i in it.get_input_details(): print("  in ", i["name"], i["shape"], i["dtype"], i["quantization"])
        for o in it.get_output_details(): print("  out", o["name"], o["shape"], o["dtype"])

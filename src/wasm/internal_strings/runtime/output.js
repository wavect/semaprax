// Program output is staged here and leaves only in a successful outcome.
const OUTPUT_LIMIT=65536;
function createTextOutput({authenticate,checkedMemory,refuse,fail}){
  let staged=[[],[]],total=0;
  function source(carrier,memory){
    if(!memory)return authenticate(carrier).bytes;
    if(typeof carrier!=="bigint"||carrier<0n)fail();
    const pointer=Number(carrier>>32n),length=Number(carrier&0xffffffffn);
    if(length>65536||pointer>65536-length)fail();
    return new Bytes(checkedMemory(),pointer,length);
  }
  function join(chunks){
    let size=0;for(const chunk of chunks)size+=chunk.length;
    const bytes=new Bytes(size);let offset=0;
    for(const chunk of chunks){apply(byteSet,bytes,[chunk,offset]);offset+=chunk.length}
    return bytes;
  }
  // Flags: 1 is stderr, 2 is guest memory, 4 has a checked budget failure.
  function output_write(carrier,flags){
    if(!Number.isInteger(flags)||flags<0||flags>7)fail();
    const bytes=source(carrier,(flags&2)!==0);
    if(bytes.length>OUTPUT_LIMIT-total)return (flags&4)!==0?72:refuse("output_bytes");
    if(bytes.length!==0){
      const copy=new Bytes(bytes.length);apply(byteSet,copy,[bytes,0]);
      staged[flags&1].push(copy);total+=copy.length;
    }
    return 0;
  }
  function begin(){staged=[[],[]];total=0}
  function take(status){
    const [stdout,stderr]=staged;begin();
    return status===0?{stdout:join(stdout),stderr:join(stderr)}:null;
  }
  return {operations:{output_write},begin,take};
}
